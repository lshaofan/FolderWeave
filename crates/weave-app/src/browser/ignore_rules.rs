//! 授权根下的浏览过滤器。所有匹配只比较单段名称，客户端从不提供写入路径。
mod journal;

use super::{allows_project_write, BrowseError, Browser, FolderPage, StorageHint};
use crate::workspace::{WorkspaceError, WorkspaceStore};
use journal::Journal;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{ffi::OsStr, path::Path};
use unicode_normalization::UnicodeNormalization;

type Result<T> = std::result::Result<T, IgnoreError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "code", rename_all = "SCREAMING_SNAKE_CASE")]
pub enum IgnoreError {
    StaleSession,
    StorageError,
    RulesChanged,
    InvalidRules,
    ReadOnly,
    AllowFileRequired,
    #[serde(untagged)]
    Root(BrowseError),
}

impl From<BrowseError> for IgnoreError {
    fn from(value: BrowseError) -> Self {
        Self::Root(value)
    }
}
impl From<WorkspaceError> for IgnoreError {
    fn from(err: WorkspaceError) -> Self {
        match err {
            WorkspaceError::StaleSession => Self::StaleSession,
            _ => Self::StorageError,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Kind {
    Name,
    Extension,
    Directory,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Rule {
    kind: Kind,
    value: String,
}

impl Rule {
    fn matches(&self, name: &str, folder: bool) -> bool {
        match self.kind {
            Kind::Directory => folder && name == self.value,
            Kind::Name => !folder && name == self.value,
            Kind::Extension => {
                !folder
                    && Path::new(name)
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case(&self.value))
            }
        }
    }
}

fn validate(rules: &[Rule]) -> Result<()> {
    if rules.len() > 128 {
        return Err(IgnoreError::InvalidRules);
    }
    for (index, rule) in rules.iter().enumerate() {
        let s = rule.value.as_str();
        if s.is_empty()
            || s != s.trim()
            || s.len() > 255
            || s.contains(char::is_control)
            || s.contains(['/', '\\', ':', '*', '?'])
            || matches!(s, "." | "..")
            || (rule.kind == Kind::Extension && s.contains('.'))
            || rules[..index].contains(rule)
        {
            return Err(IgnoreError::InvalidRules);
        }
    }
    Ok(())
}

#[derive(Clone)]
pub(super) struct Filter {
    rules: Vec<Rule>,
    pub(super) follow_git: bool,
}
impl Default for Filter {
    fn default() -> Self {
        Self {
            rules: Vec::new(),
            follow_git: true,
        }
    }
}
impl Filter {
    pub(super) fn customized(&self) -> bool {
        !self.rules.is_empty()
    }
    pub(super) fn ignored(&self, name: &OsStr, folder: bool) -> bool {
        if self.rules.is_empty() {
            return false;
        }
        let Some(name) = name.to_str() else {
            return false;
        };
        let normalized = name.nfc().collect::<String>();
        self.rules
            .iter()
            .any(|rule| rule.matches(&normalized, folder))
    }
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum Scope {
    Global,
    Project,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct IgnoreEdit {
    version: u32,
    scope: Scope,
    pub revision: String,
    rules: Vec<Rule>,
    follow_git: bool,
    allow_file: bool,
}
impl IgnoreEdit {
    pub fn is_global(&self) -> bool {
        self.scope == Scope::Global
    }
}

#[derive(Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
enum ProjectState {
    Missing,
    ReadOnly,
    Blocked,
    Private,
    Project,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IgnoreView {
    version: u32,
    pub revision: String,
    global: Vec<Rule>,
    project: Vec<Rule>,
    follow_git: bool,
    global_writable: bool,
    project_state: ProjectState,
}

struct Snapshot {
    index_allowed: bool,
    bindings: crate::first_save::catalog::Bindings,
    view: IgnoreView,
    global: Option<Journal>,
    project: Option<Journal>,
}

impl super::AuthorizedRoot {
    pub(crate) fn portable_rules(&self, owner: &str) -> Result<(Option<String>, String)> {
        let journal = Journal::read(&self.dir, ".folderweaveignore".into(), owner)?;
        if journal.interrupted {
            return Err(IgnoreError::RulesChanged);
        }
        Ok((
            (journal.serial > 0).then(|| owner.to_owned()),
            journal.stamp(),
        ))
    }
}

impl Browser {
    pub(crate) fn ensure_rename_rules(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
    ) -> std::result::Result<(), crate::project::ProjectError> {
        use crate::project::ProjectError::ReadOnly;
        let snapshot = self
            .rules_snapshot(store, session, &self.cursor, false)
            .map_err(|_| ReadOnly)?;
        if !snapshot.index_allowed
            || snapshot.global.as_ref().is_none_or(|j| j.interrupted)
            || snapshot.project.as_ref().is_none_or(|j| j.interrupted)
            || matches!(
                snapshot.view.project_state,
                ProjectState::Missing | ProjectState::Blocked
            )
        {
            return Err(ReadOnly);
        }
        // 只检查已授权根。即使只读预演也不能向上探测未选择的父目录。
        let root = self.rules_root().map_err(|_| ReadOnly)?;
        if root.path.iter().any(|n| n.eq_ignore_ascii_case(".git"))
            || !matches!(root.dir.symlink_metadata(".git"), Err(e) if e.kind()==std::io::ErrorKind::NotFound)
            || super::administration_root(&root.dir)
        {
            return Err(ReadOnly);
        }
        Ok(())
    }
    fn rules_snapshot(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
        cursor: &str,
        preview: bool,
    ) -> Result<Snapshot> {
        let mut scope = store.project_scope(session)?;
        scope.preview_only = preview;
        if cursor != self.cursor {
            return Err(BrowseError::StalePage.into());
        }
        self.open_trail(&self.trail)?;
        let root = self.rules_root()?;
        let workspace = store.current()?;
        let writable = workspace.mode.can_organize();
        let space = workspace.active_id;
        let global = Journal::read(&store.home, format!("ignore-{space}.jsonl"), &space).ok();
        let mut view = IgnoreView {
            version: 1,
            revision: String::new(),
            global: global.as_ref().map(Journal::rules).unwrap_or_default(),
            project: vec![],
            follow_git: global
                .as_ref()
                .and_then(Journal::follow_git)
                .unwrap_or(true),
            global_writable: writable
                && allows_project_write(&store.home)
                && global.as_ref().is_some_and(|file| !file.interrupted),
            project_state: ProjectState::Blocked,
        };
        let mut project = None;
        let mut stamps = vec![
            root.key.clone(),
            space.clone(),
            session.into(),
            cursor.into(),
        ];
        if let Some(global) = &global {
            stamps.push(global.stamp());
        }
        let mut bindings = Default::default();
        let context = scope.catalog_data(&root);
        // 损坏或不支持的未登记项目仍可浏览普通目录。已登记根失联、身份冲突、
        // 迁移中断和本机登记损坏时，不能按空项目读取或发布持久索引。
        let mut index_allowed = match &context {
            Ok(_) => true,
            Err(
                crate::project::ProjectError::InvalidProject
                | crate::project::ProjectError::NewerFormat,
            ) => scope.require_unbound(&root).is_ok(),
            Err(_) => false,
        };
        if !index_allowed {
            view.global_writable = false;
        }
        if let Ok(context) = context {
            let crate::first_save::catalog::CatalogContext {
                current,
                index,
                temporary,
                portable_rules_owner,
            } = context;
            store.catalog_scope(&root.key, temporary, &self.temporary)?;
            if temporary {
                view.global_writable = false;
            }
            bindings = index;
            if let Some(p) = current.project {
                stamps.push(p.id.clone());
                let private = format!("ignore-{space}-{}-{}.jsonl", root.key, p.id);
                if let (Ok(local), Ok(personal)) = (
                    Journal::read(
                        &root.dir,
                        ".folderweaveignore".into(),
                        portable_rules_owner.as_deref().unwrap_or(&p.id),
                    ),
                    Journal::read(&store.home, private, &p.id),
                ) {
                    stamps.extend([local.stamp(), personal.stamp()]);
                    let portable = current.storage == StorageHint::Project
                        && root.storage == StorageHint::Project;
                    let (mut target, other) = if portable {
                        (local, personal)
                    } else {
                        (personal, local)
                    };
                    if target.serial != other.serial || target.serial == 0 {
                        view.project = if other.serial > target.serial {
                            other.rules()
                        } else {
                            target.rules()
                        };
                        target.serial = target.serial.max(other.serial);
                        view.project_state = if target.interrupted || other.interrupted {
                            ProjectState::Blocked
                        } else if temporary
                            || !writable
                            || !root.writable
                            || (!portable && !allows_project_write(&store.home))
                        {
                            ProjectState::ReadOnly
                        } else if portable {
                            ProjectState::Project
                        } else {
                            ProjectState::Private
                        };
                        project = Some(target);
                    }
                }
                // 日志损坏、归属不符或同修订冲突时没有可追加的目标。
                // 浏览仍可诊断，索引不能把无法核验的规则当成空规则。
                index_allowed = view.project_state != ProjectState::Blocked;
            } else {
                view.project_state = ProjectState::Missing;
            }
        }
        let bytes = serde_json::to_vec(&(&view, stamps)).map_err(|_| IgnoreError::StorageError)?;
        view.revision = super::project_root::hex_digest(Sha256::new().chain_update(bytes));
        // 浏览仍可诊断规则文件，持久目录必须能验证全局日志的完整性。
        index_allowed &= global.as_ref().is_some_and(|journal| !journal.interrupted);
        Ok(Snapshot {
            index_allowed,
            bindings,
            view,
            global,
            project,
        })
    }

    pub fn ignore_current(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
        cursor: &str,
    ) -> Result<IgnoreView> {
        Ok(self.rules_snapshot(store, session, cursor, false)?.view)
    }

    pub(super) fn current_filter(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
    ) -> Result<(Filter, String, crate::first_save::catalog::Bindings)> {
        self.filter_for(store, session, true, false)
    }

    /// 历史操作的原位置和待发布的新名称也须遵守当前忽略规则。
    pub fn file_operation_visible(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
        path: &[String],
    ) -> std::result::Result<bool, crate::project::ProjectError> {
        self.operation_entry_visible(store, session, path, false)
    }

    /// 新建目录与同名文件遵循不同规则，即使历史位置已失联也保留原操作类型。
    pub fn operation_entry_visible(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
        path: &[String],
        directory: bool,
    ) -> std::result::Result<bool, crate::project::ProjectError> {
        let (_, rules) = self
            .review_rules(store, session)
            .map_err(|_| crate::project::ProjectError::ReadOnly)?;
        Ok(rules.visible(path, Some(directory)))
    }

    /// 对还未写入的一组交付文件应用同一份目录、扩展名和忽略规则。
    pub fn planned_files_visible(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
        paths: &[Vec<String>],
    ) -> std::result::Result<bool, crate::project::ProjectError> {
        let (_, rules) = self
            .review_rules(store, session)
            .map_err(|_| crate::project::ProjectError::ReadOnly)?;
        Ok(paths.iter().all(|p| rules.visible(p, Some(false))))
    }

    pub(crate) fn review_rules(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
    ) -> Result<(String, HistoryRules<'_>)> {
        let (filter, revision, _) = self.current_filter(store, session)?;
        let root = if filter.follow_git {
            Some(super::Probe::discover(
                &self.root,
                &self.path,
                &[],
                self.grant.as_ref(),
            )?)
        } else {
            None
        };
        Ok((
            revision,
            HistoryRules {
                browser: self,
                filter,
                root,
            },
        ))
    }

    pub(super) fn filter_for(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
        for_index: bool,
        preview: bool,
    ) -> Result<(Filter, String, crate::first_save::catalog::Bindings)> {
        let snapshot = self.rules_snapshot(store, session, &self.cursor, preview)?;
        if for_index && !snapshot.index_allowed {
            return Err(IgnoreError::RulesChanged);
        }
        let view = snapshot.view;
        Ok((
            Filter {
                rules: view
                    .global
                    .into_iter()
                    .chain(view.project)
                    .map(|mut rule| {
                        rule.value = rule.value.nfc().collect();
                        rule
                    })
                    .collect(),
                follow_git: view.follow_git,
            },
            view.revision,
            snapshot.bindings,
        ))
    }

    pub fn load_rules(&mut self, store: &mut WorkspaceStore, session: &str) -> Result<FolderPage> {
        let (filter, _, _) = self.filter_for(store, session, false, false)?;
        let prior = std::mem::replace(&mut self.filter, filter);
        let page = self.read_page(self.trail.clone(), 1, self.show_ignored, false);
        if page.is_err() {
            self.filter = prior;
        }
        Ok(page?)
    }

    pub fn ignore_save(
        &mut self,
        store: &mut WorkspaceStore,
        session: &str,
        cursor: &str,
        edit: IgnoreEdit,
    ) -> Result<FolderPage> {
        if edit.version != 1 {
            return Err(IgnoreError::InvalidRules);
        }
        validate(&edit.rules)?;
        let snapshot = self.rules_snapshot(store, session, cursor, false)?;
        let view = snapshot.view;
        if view.revision != edit.revision {
            return Err(IgnoreError::RulesChanged);
        }
        let target = if edit.is_global() {
            if edit.allow_file {
                return Err(IgnoreError::InvalidRules);
            }
            if !view.global_writable {
                return Err(IgnoreError::ReadOnly);
            }
            snapshot.global
        } else {
            if edit.follow_git != view.follow_git {
                return Err(IgnoreError::InvalidRules);
            }
            match view.project_state {
                ProjectState::Project if !edit.allow_file => {
                    return Err(IgnoreError::AllowFileRequired)
                }
                ProjectState::Private if edit.allow_file => return Err(IgnoreError::RulesChanged),
                ProjectState::Private | ProjectState::Project => (),
                _ => return Err(IgnoreError::ReadOnly),
            }
            snapshot.project
        }
        .ok_or(IgnoreError::ReadOnly)?;
        target.append(&edit, || {
            let latest = self.ignore_current(store, session, cursor)?;
            if latest.revision != edit.revision {
                return Err(IgnoreError::RulesChanged);
            }
            Ok(())
        })?;
        self.load_rules(store, session)
    }
}

pub(crate) struct HistoryRules<'a> {
    browser: &'a Browser,
    filter: Filter,
    root: Option<super::Probe>,
}

impl HistoryRules<'_> {
    // 旧位置不能反向授权读取。仅在授权根内按当前规则核对各段，不读取原件正文。
    pub(crate) fn visible(&self, path: &[String], folder: Option<bool>) -> bool {
        use cap_fs_ext::MetadataExt;
        let browser = self.browser;
        let mut trail = Vec::new();
        let mut probe = self.root.as_ref();
        let mut nested;
        let mut missing = None;
        for (i, part) in path.iter().enumerate() {
            let name = OsStr::new(part);
            let last = i + 1 == path.len();
            if Path::new(part).file_name() != Some(name) || super::is_private(name) {
                return false;
            }
            let kind = if last { folder } else { Some(true) };
            if [false, true]
                .into_iter()
                .any(|folder| kind.is_none_or(|k| k == folder) && self.filter.ignored(name, folder))
            {
                return false;
            }
            let Some(git) = probe else {
                continue;
            };
            let query = path[missing.unwrap_or(i)..=i]
                .iter()
                .collect::<std::path::PathBuf>();
            if (git.view.is_some() && !git.available())
                || [false, true].into_iter().any(|folder| {
                    kind.is_none_or(|k| k == folder) && git.ignored(query.as_os_str(), folder)
                })
            {
                return false;
            }
            if last || missing.is_some() {
                continue;
            }
            let Ok(dir) = browser.open_trail(&trail) else {
                return false;
            };
            let meta = match dir.symlink_metadata(name) {
                Ok(meta) => meta,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    missing = Some(i);
                    continue;
                }
                Err(_) => return false,
            };
            if !meta.is_dir()
                || super::is_link(&meta)
                || !dir.dir_metadata().is_ok_and(|m| m.dev() == meta.dev())
            {
                return false;
            }
            trail.push(super::Folder {
                name: name.to_owned(),
                identity: super::identity(&meta),
            });
            let Ok(child) = browser.open_trail(&trail) else {
                return false;
            };
            if super::administration_root(&child) {
                return false;
            }
            let Ok(current) = super::Probe::discover(
                &browser.root,
                &browser.path,
                &trail,
                browser.grant.as_ref(),
            ) else {
                return false;
            };
            nested = current;
            probe = Some(&nested);
        }
        true
    }
}
