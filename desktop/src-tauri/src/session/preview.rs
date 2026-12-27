//! D01/D02/D03 预览偏好、离线组件、缓存与 H01 格式升级的宿主会话接入。
use super::*;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use weave_app::{
    preview_prefs::{CopyKind, OpenBehavior, PreviewMode, PreviewPrefsView},
    upgrade::UpgradePlan,
};
use weave_preview::{
    cache::{prefetch_limit, CacheStatusView, PreviewCache, DEFAULT_BUDGET_BYTES},
    components::{current_platform, list_installed, ComponentListView},
};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum WireOpenBehavior {
    Builtin,
    SystemDefault,
    AskEachTime,
    LocalApp {
        app_path: String,
    },
    CustomApp {
        app_id: String,
        display_name: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct WirePreviewPrefs {
    pub version: u32,
    pub default_mode: PreviewMode,
    pub format_behaviors: BTreeMap<String, WireOpenBehavior>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyTargetReply {
    pub version: u32,
    pub kind: CopyKind,
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub copied: Option<bool>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpgradeApplyReply {
    #[serde(flatten)]
    pub plan: UpgradePlan,
    pub from_version: u32,
    pub recovery_kept: bool,
}

fn to_core_behavior(wire: WireOpenBehavior) -> OpenBehavior {
    match wire {
        WireOpenBehavior::Builtin => OpenBehavior::Builtin,
        WireOpenBehavior::SystemDefault => OpenBehavior::SystemDefault,
        WireOpenBehavior::AskEachTime => OpenBehavior::AskEachTime,
        WireOpenBehavior::LocalApp { app_path } => {
            let display = Path::new(&app_path)
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or(&app_path)
                .to_owned();
            OpenBehavior::CustomApp {
                app_id: app_path,
                display_name: display,
            }
        }
        WireOpenBehavior::CustomApp {
            app_id,
            display_name,
        } => OpenBehavior::CustomApp {
            app_id,
            display_name,
        },
    }
}

fn to_wire_behavior(core: OpenBehavior) -> WireOpenBehavior {
    match core {
        OpenBehavior::Builtin => WireOpenBehavior::Builtin,
        OpenBehavior::SystemDefault => WireOpenBehavior::SystemDefault,
        OpenBehavior::AskEachTime => WireOpenBehavior::AskEachTime,
        OpenBehavior::CustomApp { app_id, .. } => WireOpenBehavior::LocalApp { app_path: app_id },
    }
}

fn to_wire_prefs(view: PreviewPrefsView) -> WirePreviewPrefs {
    WirePreviewPrefs {
        version: view.version,
        default_mode: view.default_mode,
        format_behaviors: view
            .format_behaviors
            .into_iter()
            .map(|(k, v)| (k, to_wire_behavior(v)))
            .collect(),
    }
}

impl Desktop {
    fn preview_components_root(&self, space_id: &str) -> PathBuf {
        self.root.join("spaces").join(space_id).join("components")
    }

    fn preview_cache_root(&self, space_id: &str) -> PathBuf {
        self.root.join("spaces").join(space_id).join("cache")
    }

    pub fn preview_prefs_read(&self, session: &str) -> Result<WirePreviewPrefs> {
        let mut inner = self.active(session)?;
        let view = inner.store()?.preview_prefs_read(session)?;
        Ok(to_wire_prefs(view))
    }

    pub fn preview_prefs_save(
        &self,
        session: &str,
        prefs: WirePreviewPrefs,
    ) -> Result<WirePreviewPrefs> {
        let core = PreviewPrefsView {
            version: prefs.version,
            default_mode: prefs.default_mode,
            format_behaviors: prefs
                .format_behaviors
                .into_iter()
                .map(|(k, v)| (k, to_core_behavior(v)))
                .collect(),
        };
        let mut inner = self.active(session)?;
        let saved = inner.store()?.preview_prefs_save(session, &core)?;
        Ok(to_wire_prefs(saved))
    }

    pub fn preview_components_list(&self, session: &str) -> Result<ComponentListView> {
        let space_id = {
            let mut inner = self.active(session)?;
            let store = inner.store()?;
            store.validate(session)?;
            store.current()?.active_id
        };
        list_installed(&self.preview_components_root(&space_id), current_platform())
            .map_err(|_| WorkspaceError::StorageError.into())
    }

    pub fn preview_cache_status(&self, session: &str) -> Result<CacheStatusView> {
        let (space_id, max_prefetch) = {
            let mut inner = self.active(session)?;
            let store = inner.store()?;
            store.validate(session)?;
            let id = store.current()?.active_id;
            let mode = inner.tasks.effective_mode_name();
            (id, prefetch_limit(mode))
        };
        let cache = PreviewCache::open(&self.preview_cache_root(&space_id), DEFAULT_BUDGET_BYTES)
            .map_err(|_| WorkspaceError::StorageError)?;
        Ok(cache.status(0, max_prefetch))
    }

    pub fn preview_cache_clear(&self, session: &str) -> Result<CacheStatusView> {
        let (space_id, max_prefetch) = {
            let mut inner = self.active(session)?;
            let store = inner.store()?;
            store.validate(session)?;
            let id = store.current()?.active_id;
            let mode = inner.tasks.effective_mode_name();
            (id, prefetch_limit(mode))
        };
        let mut cache =
            PreviewCache::open(&self.preview_cache_root(&space_id), DEFAULT_BUDGET_BYTES)
                .map_err(|_| WorkspaceError::StorageError)?;
        cache
            .clear_all()
            .map_err(|_| WorkspaceError::StorageError)?;
        Ok(cache.status(0, max_prefetch))
    }

    pub fn preview_copy_target(
        &self,
        session: &str,
        cursor: &str,
        record_id: &str,
        kind: CopyKind,
    ) -> Result<CopyTargetReply> {
        self.preview_copy_with(
            session,
            cursor,
            record_id,
            kind,
            workbench_hub::targets::external::copy_preview_path,
        )
    }

    fn preview_copy_with(
        &self,
        session: &str,
        cursor: &str,
        record_id: &str,
        kind: CopyKind,
        copy: impl FnOnce(&str) -> Result<()>,
    ) -> Result<CopyTargetReply> {
        self.review_snapshot(session, cursor, |inner, browser, _| {
            let view = inner.store()?.file_review(session, browser, cursor)?;
            let item = view
                .items
                .iter()
                .find(|entry| entry.id == record_id && entry.available)
                .ok_or(ProjectError::StorageChanged)?;
            let value = inner
                .store()?
                .project_scope(session)?
                .format_copy_for_root(browser, cursor, &item.path, kind)?;
            let (value, copied) = if kind == CopyKind::FullPath {
                copy(&value)?;
                (String::new(), Some(true))
            } else {
                (value, None)
            };
            Ok(CopyTargetReply {
                version: 1,
                kind,
                value,
                copied,
            })
        })
    }

    pub fn upgrade_plan(&self, session: &str, cursor: &str) -> Result<UpgradePlan> {
        self.with_tab(session, cursor, true, |inner, browser, page| {
            page.require_bound()?;
            let plan = inner
                .store()?
                .project_scope(session)?
                .upgrade_plan(browser, cursor)?;
            Ok(plan)
        })
    }

    pub fn upgrade_apply(
        &self,
        session: &str,
        cursor: &str,
        expected_version: u32,
    ) -> Result<UpgradeApplyReply> {
        self.with_tab(session, cursor, true, |inner, browser, page| {
            page.require_bound()?;
            let result = inner.store()?.project_scope(session)?.upgrade_apply(
                browser,
                cursor,
                expected_version,
            )?;
            let plan = inner
                .store()?
                .project_scope(session)?
                .upgrade_plan(browser, cursor)?;
            self.refresh_project_catalog(inner, cursor)?;
            Ok(UpgradeApplyReply {
                plan,
                from_version: result.from_version,
                recovery_kept: !result.backup_dir_name.is_empty(),
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::tempdir;

    #[test]
    fn preview_prefs_components_cache_and_copy_target_respect_space_isolation() {
        let home = tempdir().unwrap();
        let root = tempdir().unwrap();
        fs::create_dir(root.path().join("设计")).unwrap();
        fs::write(root.path().join("设计/图纸.pdf"), b"pdf").unwrap();
        let host = Desktop::new(home.path().into());
        let s1 = host.current().unwrap().session;
        let page = host
            .selected(&s1, host.begin(&s1).unwrap(), Some(root.path()))
            .unwrap()
            .unwrap();
        host.project_save(&s1, &page.cursor, "测试项目", StorageHint::Project, false)
            .unwrap();

        let defaults = host.preview_prefs_read(&s1).unwrap();
        assert_eq!(defaults.default_mode, PreviewMode::Side);
        assert!(defaults.format_behaviors.is_empty());

        let mut next = defaults.clone();
        next.default_mode = PreviewMode::Split;
        next.format_behaviors.insert(
            "pdf".into(),
            WireOpenBehavior::LocalApp {
                app_path: "/Applications/Preview.app".into(),
            },
        );
        let saved = host.preview_prefs_save(&s1, next).unwrap();
        assert_eq!(saved.default_mode, PreviewMode::Split);
        assert_eq!(
            saved.format_behaviors.get("pdf"),
            Some(&WireOpenBehavior::LocalApp {
                app_path: "/Applications/Preview.app".into()
            })
        );

        // 拒绝 Shell 注入
        let mut bad = saved.clone();
        bad.format_behaviors.insert(
            "txt".into(),
            WireOpenBehavior::LocalApp {
                app_path: "/bin/sh; rm -rf /".into(),
            },
        );
        assert!(host.preview_prefs_save(&s1, bad).is_err());

        // 组件与缓存状态
        let comps = host.preview_components_list(&s1).unwrap();
        assert_eq!(comps.version, 1);
        assert!(comps.components.is_empty());
        let cache = host.preview_cache_status(&s1).unwrap();
        assert_eq!(cache.budget_bytes, DEFAULT_BUDGET_BYTES);
        let cleared = host.preview_cache_clear(&s1).unwrap();
        assert_eq!(cleared.used_bytes, 0);

        // 安全路径复制
        let review = host.file_review(&s1, &page.cursor).unwrap();
        let id = &review
            .items
            .iter()
            .find(|item| item.kind == "file")
            .unwrap()
            .id;
        let name = host
            .preview_copy_target(&s1, &page.cursor, id, CopyKind::FileName)
            .unwrap();
        assert_eq!(name.value, "图纸.pdf");
        let rel = host
            .preview_copy_target(&s1, &page.cursor, id, CopyKind::RelativePath)
            .unwrap();
        assert_eq!(rel.value, "设计/图纸.pdf");
        let full = host
            .preview_copy_with(&s1, &page.cursor, id, CopyKind::FullPath, |value| {
                assert!(Path::new(value).is_absolute());
                assert_eq!(fs::read(value).unwrap(), b"pdf");
                Ok(())
            })
            .unwrap();
        assert!(full.value.is_empty());
        assert_eq!(full.copied, Some(true));
        assert!(host
            .preview_copy_with(&s1, &page.cursor, id, CopyKind::FullPath, |_| Err(
                BrowseError::AccessDenied.into()
            ))
            .is_err());

        // 项目升级计划：已是 v1，不开启周期备份
        let plan = host.upgrade_plan(&s1, &page.cursor).unwrap();
        assert_eq!(plan.current_version, 1);
        assert!(!plan.needs_upgrade);
        assert!(!plan.auto_backup_enabled);
    }
}
