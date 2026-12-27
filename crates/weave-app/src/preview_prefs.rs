//! D02 预览偏好与外部打开安全计划（Q49、Q60、Q144）。
//! 偏好仅保存在应用私有 `workspaces.db` 中并按工作空间严格隔离，绝不改写系统默认文件关联，
//! 也不接受任意 Shell 命令或命令行参数注入。
use crate::{
    browser::{is_private, BrowseError},
    first_save::catalog::valid_path,
    project::ProjectError,
    workspace::{WorkspaceError, WorkspaceStore},
};
use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    path::{Component, Path, PathBuf},
};

pub const PREVIEW_PREFS_VERSION: u32 = 1;
pub const MAX_FORMAT_BEHAVIORS: usize = 128;
const MAX_APP_TEXT_CHARS: usize = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PreviewMode {
    #[default]
    Side,
    Fullscreen,
    Window,
    Split,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum OpenBehavior {
    Builtin,
    SystemDefault,
    AskEachTime,
    CustomApp {
        app_id: String,
        display_name: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PreviewPrefsView {
    pub version: u32,
    pub default_mode: PreviewMode,
    pub format_behaviors: BTreeMap<String, OpenBehavior>,
}

impl Default for PreviewPrefsView {
    fn default() -> Self {
        Self {
            version: PREVIEW_PREFS_VERSION,
            default_mode: PreviewMode::Side,
            format_behaviors: BTreeMap::new(),
        }
    }
}

#[derive(Deserialize)]
struct PrefsVersionHeader {
    version: u32,
}

fn is_forbidden_shell_char(ch: char) -> bool {
    matches!(
        ch,
        ';' | '|'
            | '&'
            | '$'
            | '`'
            | '\n'
            | '\r'
            | '<'
            | '>'
            | '('
            | ')'
            | '{'
            | '}'
            | '\''
            | '"'
            | '!'
            | '*'
            | '?'
            | '\\'
            | '\0'
    )
}

/// 扩展名规范化为小写 1..=16 ASCII 字母数字，禁止前导点与非法字符。
pub fn normalize_extension(ext: &str) -> Result<String, WorkspaceError> {
    if !(1..=16).contains(&ext.len()) || !ext.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return Err(WorkspaceError::InvalidName);
    }
    Ok(ext.to_ascii_lowercase())
}

pub fn validate_open_behavior(behavior: &OpenBehavior) -> Result<(), WorkspaceError> {
    let OpenBehavior::CustomApp {
        app_id,
        display_name,
    } = behavior
    else {
        return Ok(());
    };
    let id_chars = app_id.chars().count();
    if !(1..=MAX_APP_TEXT_CHARS).contains(&id_chars)
        || app_id.trim() != app_id
        || app_id
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || is_forbidden_shell_char(c))
        || app_id.starts_with('-')
        || app_id.contains("--")
        || app_id.contains("..")
    {
        return Err(WorkspaceError::InvalidName);
    }
    let name_chars = display_name.chars().count();
    if !(1..=MAX_APP_TEXT_CHARS).contains(&name_chars)
        || display_name.trim() != display_name
        || display_name
            .chars()
            .any(|c| c.is_control() || is_forbidden_shell_char(c))
        || display_name.contains("--")
        || display_name
            .split_whitespace()
            .any(|token| token.starts_with('-'))
    {
        return Err(WorkspaceError::InvalidName);
    }
    Ok(())
}

impl PreviewPrefsView {
    pub fn normalized(&self) -> Result<Self, WorkspaceError> {
        if self.version > PREVIEW_PREFS_VERSION {
            return Err(WorkspaceError::NewerFormat);
        }
        if self.version != PREVIEW_PREFS_VERSION {
            return Err(WorkspaceError::InvalidLayout);
        }
        if self.format_behaviors.len() > MAX_FORMAT_BEHAVIORS {
            return Err(WorkspaceError::CatalogLimit);
        }
        let mut normalized = BTreeMap::new();
        for (ext, behavior) in &self.format_behaviors {
            let key = normalize_extension(ext)?;
            validate_open_behavior(behavior)?;
            if normalized.insert(key, behavior.clone()).is_some() {
                return Err(WorkspaceError::DuplicateName);
            }
        }
        Ok(Self {
            version: PREVIEW_PREFS_VERSION,
            default_mode: self.default_mode,
            format_behaviors: normalized,
        })
    }

    pub fn behavior_for(&self, ext: &str) -> Result<OpenBehavior, WorkspaceError> {
        let key = normalize_extension(ext)?;
        Ok(self
            .format_behaviors
            .get(&key)
            .cloned()
            .unwrap_or(OpenBehavior::Builtin))
    }
}

impl WorkspaceStore {
    pub fn preview_prefs_read(
        &mut self,
        session: &str,
    ) -> Result<PreviewPrefsView, WorkspaceError> {
        self.validate(session)?;
        if !self.db.table_exists(None, "preview_prefs_v1")? {
            return Ok(PreviewPrefsView::default());
        }
        let row: Option<String> = self
            .db
            .query_row(
                "SELECT data FROM preview_prefs_v1 WHERE space_id = (SELECT active_id FROM selection)",
                [],
                |row| row.get(0),
            )
            .optional()?;
        let Some(data) = row else {
            return Ok(PreviewPrefsView::default());
        };
        let header: PrefsVersionHeader =
            serde_json::from_str(&data).map_err(|_| WorkspaceError::StorageError)?;
        if header.version > PREVIEW_PREFS_VERSION {
            return Err(WorkspaceError::NewerFormat);
        }
        let prefs: PreviewPrefsView =
            serde_json::from_str(&data).map_err(|_| WorkspaceError::StorageError)?;
        prefs.normalized()
    }

    // 旧 D02 文本只表达偏好。原生面板确认的应用凭据按空间和扩展名单独保存，
    // 不从常规偏好输入接收、也不交给渲染层。
    pub fn approved_handler(
        &mut self,
        session: &str,
        ext: &str,
    ) -> Result<Option<String>, WorkspaceError> {
        let ext = normalize_extension(ext)?;
        let OpenBehavior::CustomApp { app_id, .. } =
            self.preview_prefs_read(session)?.behavior_for(&ext)?
        else {
            return Ok(None);
        };
        if !self.db.table_exists(None, "preview_handlers_v1")? {
            return Ok(None);
        }
        Ok(self.db.query_row("SELECT proof FROM preview_handlers_v1 WHERE space_id=(SELECT active_id FROM selection) AND ext=?1 AND app=?2", [&ext,&app_id],|row|row.get(0)).optional()?)
    }

    pub fn remember_handler(
        &mut self,
        session: &str,
        ext: &str,
        app: &str,
        proof: &str,
    ) -> Result<(), WorkspaceError> {
        let ext = normalize_extension(ext)?;
        if app.is_empty()
            || !app
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_".contains(&b))
            || proof.len() > 512
            || !proof.starts_with(&format!("{app}:"))
            || !proof
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_:".contains(&b))
        {
            return Err(WorkspaceError::InvalidName);
        }
        let mut prefs = self.preview_prefs_read(session)?;
        prefs.format_behaviors.insert(
            ext.clone(),
            OpenBehavior::CustomApp {
                app_id: app.into(),
                display_name: app.into(),
            },
        );
        self.store_preview_prefs(session, &prefs, Some((&ext, app, proof)))?;
        Ok(())
    }

    pub fn preview_prefs_save(
        &mut self,
        session: &str,
        prefs: &PreviewPrefsView,
    ) -> Result<PreviewPrefsView, WorkspaceError> {
        self.store_preview_prefs(session, prefs, None)
    }

    fn store_preview_prefs(
        &mut self,
        session: &str,
        prefs: &PreviewPrefsView,
        approved: Option<(&str, &str, &str)>,
    ) -> Result<PreviewPrefsView, WorkspaceError> {
        self.validate(session)?;
        let normalized = prefs.normalized()?;
        let payload =
            serde_json::to_string(&normalized).map_err(|_| WorkspaceError::StorageError)?;
        let tx = self.db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS preview_prefs_v1 (
                space_id TEXT PRIMARY KEY,
                data TEXT
            )",
        )?;
        tx.execute(
            "INSERT INTO preview_prefs_v1 (space_id, data)
             VALUES ((SELECT active_id FROM selection), ?1)
             ON CONFLICT(space_id) DO UPDATE SET data = excluded.data",
            [&payload],
        )?;
        if approved.is_some() || tx.table_exists(None, "preview_handlers_v1")? {
            tx.execute_batch(
                "CREATE TABLE IF NOT EXISTS preview_handlers_v1 (
                space_id TEXT, ext TEXT, app TEXT, proof TEXT, PRIMARY KEY(space_id,ext)
            )",
            )?;
            // 一旦切走偏好便撤回旧凭据，手填相同应用名也不能重新启用。
            let mut stmt=tx.prepare("SELECT ext,app FROM preview_handlers_v1 WHERE space_id=(SELECT active_id FROM selection)")?;
            let prior = stmt
                .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?
                .collect::<rusqlite::Result<Vec<_>>>()?;
            for (ext, app) in prior {
                if !matches!(normalized.format_behaviors.get(&ext), Some(OpenBehavior::CustomApp{app_id,..}) if app_id==&app)
                {
                    tx.execute("DELETE FROM preview_handlers_v1 WHERE space_id=(SELECT active_id FROM selection) AND ext=?1",[ext])?;
                }
            }
            if let Some((ext, app, proof)) = approved {
                tx.execute("INSERT OR REPLACE INTO preview_handlers_v1(space_id,ext,app,proof) VALUES ((SELECT active_id FROM selection),?1,?2,?3)",[ext,app,proof])?;
            }
        }
        tx.commit()?;
        Ok(normalized)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum CopyKind {
    FileName,
    RelativePath,
    FullPath,
}

fn validate_root_path(root: &Path) -> Result<(), ProjectError> {
    if !root.is_absolute() {
        return Err(ProjectError::InvalidName);
    }
    let Some(root_str) = root.to_str() else {
        return Err(ProjectError::InvalidName);
    };
    if root_str.is_empty() || root_str.chars().any(char::is_control) {
        return Err(ProjectError::InvalidName);
    }
    for component in root.components() {
        match component {
            Component::ParentDir | Component::CurDir => return Err(ProjectError::InvalidName),
            Component::Normal(part) if is_private(part) => return Err(ProjectError::InvalidName),
            _ => {}
        }
    }
    Ok(())
}

/// 校验授权根与相对路径段合法后，输出精确文件名、`/` 分隔相对路径或本机拼接完整路径。
pub fn format_copy_text(
    root: &Path,
    relative_segments: &[String],
    kind: CopyKind,
) -> Result<String, ProjectError> {
    validate_root_path(root)?;
    if !valid_path(relative_segments)
        || relative_segments
            .iter()
            .any(|seg| seg.chars().any(char::is_control) || seg.contains('\\'))
    {
        return Err(ProjectError::InvalidName);
    }
    match kind {
        CopyKind::FileName => Ok(relative_segments
            .last()
            .ok_or(ProjectError::InvalidName)?
            .clone()),
        CopyKind::RelativePath => Ok(relative_segments.join("/")),
        CopyKind::FullPath => {
            let mut full = PathBuf::from(root);
            for segment in relative_segments {
                full.push(segment);
            }
            full.to_str()
                .map(ToOwned::to_owned)
                .ok_or(ProjectError::InvalidName)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ExternalOpenPlan {
    SystemDefault,
    CustomApp {
        app_id: String,
        display_name: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "decision",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ExternalOpenDecision {
    Cancelled,
    UseBuiltin,
    PromptUser,
    Launch { plan: ExternalOpenPlan },
}

/// 在真正调用系统定位或本地应用前校验意图、确认态与目标存在性，绝不拼装 Shell 命令。
pub fn prepare_external_open(
    behavior: &OpenBehavior,
    confirmed: bool,
    target_exists_in_root: bool,
) -> Result<ExternalOpenDecision, ProjectError> {
    validate_open_behavior(behavior).map_err(|_| ProjectError::InvalidName)?;
    if !confirmed {
        return Ok(ExternalOpenDecision::Cancelled);
    }
    match behavior {
        OpenBehavior::Builtin => Ok(ExternalOpenDecision::UseBuiltin),
        OpenBehavior::AskEachTime => Ok(ExternalOpenDecision::PromptUser),
        OpenBehavior::SystemDefault => {
            if !target_exists_in_root {
                return Err(ProjectError::Root(BrowseError::StalePage));
            }
            Ok(ExternalOpenDecision::Launch {
                plan: ExternalOpenPlan::SystemDefault,
            })
        }
        OpenBehavior::CustomApp {
            app_id,
            display_name,
        } => {
            if !target_exists_in_root {
                return Err(ProjectError::Root(BrowseError::StalePage));
            }
            Ok(ExternalOpenDecision::Launch {
                plan: ExternalOpenPlan::CustomApp {
                    app_id: app_id.clone(),
                    display_name: display_name.clone(),
                },
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use tempfile::tempdir;

    #[test]
    fn preview_prefs_wire_format_matches_contract_fixture() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/preview-upgrade-v1.json")).unwrap();
        let expected = &fixture["previewPrefs"];

        let mut format_behaviors = BTreeMap::new();
        format_behaviors.insert("pdf".into(), OpenBehavior::Builtin);
        format_behaviors.insert("dwg".into(), OpenBehavior::AskEachTime);
        format_behaviors.insert("docx".into(), OpenBehavior::SystemDefault);
        let prefs = PreviewPrefsView {
            version: 1,
            default_mode: PreviewMode::Side,
            format_behaviors,
        };
        assert_eq!(serde_json::to_value(&prefs).unwrap(), *expected);

        let parsed: PreviewPrefsView = serde_json::from_value(expected.clone()).unwrap();
        assert_eq!(parsed, prefs);

        let custom = OpenBehavior::CustomApp {
            app_id: "com.apple.Preview".into(),
            display_name: "预览".into(),
        };
        assert_eq!(
            serde_json::to_value(&custom).unwrap(),
            json!({
                "kind": "customApp",
                "appId": "com.apple.Preview",
                "displayName": "预览"
            })
        );
    }

    #[test]
    fn manual_d02_app_text_never_proves_a_native_choice() {
        let home = tempdir().unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let current = store.current().unwrap();
        let s = &current.session;
        let mut prefs = store.preview_prefs_read(s).unwrap();
        prefs.format_behaviors.insert(
            "txt".into(),
            OpenBehavior::CustomApp {
                app_id: "/Applications/Unsafe.app".into(),
                display_name: "编辑器".into(),
            },
        );
        store.preview_prefs_save(s, &prefs).unwrap();
        assert_eq!(store.approved_handler(s, "txt").unwrap(), None);
        let proof = "test.editor:11:22:33";
        store
            .remember_handler(s, "TXT", "test.editor", proof)
            .unwrap();
        assert_eq!(
            store.approved_handler(s, "txt").unwrap().as_deref(),
            Some(proof)
        );
        assert_eq!(store.approved_handler(s, "pdf").unwrap(), None);
        let remembered = store.preview_prefs_read(s).unwrap();
        assert!(!serde_json::to_string(&remembered).unwrap().contains(proof));
        let other = store.create(s, "另一个空间").unwrap();
        store
            .preview_prefs_save(&other.session, &remembered)
            .unwrap();
        assert_eq!(store.approved_handler(&other.session, "txt").unwrap(), None);
        let back = store.switch(&other.session, &current.active_id).unwrap();
        let s = &back.session;
        assert_eq!(
            store.approved_handler(s, "txt").unwrap().as_deref(),
            Some(proof)
        );
        store.preview_prefs_save(s, &prefs).unwrap();
        store.preview_prefs_save(s, &remembered).unwrap();
        assert_eq!(store.approved_handler(s, "txt").unwrap(), None);
    }

    #[test]
    fn workspace_prefs_default_when_table_missing_and_isolate_per_space() {
        let home = tempdir().unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let first = store.current().unwrap();

        // 旧库无 preview_prefs_v1 表时返回默认值。
        let initial = store.preview_prefs_read(&first.session).unwrap();
        assert_eq!(
            serde_json::to_value(&initial).unwrap(),
            json!({
                "version": 1,
                "defaultMode": "side",
                "formatBehaviors": {}
            })
        );

        for mode in [
            PreviewMode::Side,
            PreviewMode::Fullscreen,
            PreviewMode::Window,
            PreviewMode::Split,
        ] {
            let mut behaviors = BTreeMap::new();
            behaviors.insert("PDF".into(), OpenBehavior::Builtin);
            behaviors.insert("Dwg".into(), OpenBehavior::AskEachTime);
            behaviors.insert("DOCX".into(), OpenBehavior::SystemDefault);
            behaviors.insert(
                "psd".into(),
                OpenBehavior::CustomApp {
                    app_id: "com.adobe.Photoshop".into(),
                    display_name: "Adobe Photoshop".into(),
                },
            );
            let saved = store
                .preview_prefs_save(
                    &first.session,
                    &PreviewPrefsView {
                        version: 1,
                        default_mode: mode,
                        format_behaviors: behaviors,
                    },
                )
                .unwrap();
            assert_eq!(saved.default_mode, mode);
            assert_eq!(
                saved.format_behaviors.get("pdf"),
                Some(&OpenBehavior::Builtin)
            );
            assert_eq!(
                saved.format_behaviors.get("dwg"),
                Some(&OpenBehavior::AskEachTime)
            );
            assert_eq!(
                saved.format_behaviors.get("docx"),
                Some(&OpenBehavior::SystemDefault)
            );
            assert_eq!(store.preview_prefs_read(&first.session).unwrap(), saved);
        }

        // 切换到新工作空间后偏好严格隔离，互不影响。
        let second = store.create(&first.session, "设计空间").unwrap();
        assert_eq!(
            store.preview_prefs_read(&first.session),
            Err(WorkspaceError::StaleSession)
        );
        assert_eq!(
            store.preview_prefs_read(&second.session).unwrap(),
            PreviewPrefsView::default()
        );

        let second_saved = store
            .preview_prefs_save(
                &second.session,
                &PreviewPrefsView {
                    version: 1,
                    default_mode: PreviewMode::Fullscreen,
                    format_behaviors: BTreeMap::from([("md".into(), OpenBehavior::SystemDefault)]),
                },
            )
            .unwrap();
        assert_eq!(second_saved.default_mode, PreviewMode::Fullscreen);

        // 切回原工作空间并重启存储后，原偏好完整保留。
        let back = store.switch(&second.session, &first.active_id).unwrap();
        let loaded = store.preview_prefs_read(&back.session).unwrap();
        assert_eq!(loaded.default_mode, PreviewMode::Split);
        assert!(loaded.format_behaviors.contains_key("psd"));
        assert!(!loaded.format_behaviors.contains_key("md"));

        drop(store);
        let mut reopened = WorkspaceStore::open(home.path()).unwrap();
        let s = reopened.current().unwrap().session;
        assert_eq!(reopened.preview_prefs_read(&s).unwrap(), loaded);
    }

    #[test]
    fn rejects_shell_injection_cli_args_and_invalid_extensions() {
        let home = tempdir().unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let s = store.current().unwrap().session;

        let bad_apps = [
            ("; rm -rf /", "恶意"),
            ("com.app|cat", "管道"),
            ("com.app&whoami", "后台"),
            ("$(whoami)", "命令替换"),
            ("`id`", "反引号"),
            ("com.app\nsh", "换行"),
            ("com.app\rsh", "回车"),
            ("open -a Preview", "空格传参"),
            ("--exec", "双短横参数"),
            ("-e", "单短横参数"),
            ("com.app --flag", "内嵌参数"),
            ("../bin/sh", "路径穿越"),
            ("", "空标识"),
            ("com.apple.Preview", ""),
            ("com.apple.Preview", "Preview --inject"),
            ("com.apple.Preview", "Preview -c sh"),
            ("com.apple.Preview", "Preview;rm"),
            ("com.apple.Preview", "Preview\x07"),
            (&"a".repeat(257), "超长标识"),
            ("com.apple.Preview", &"名".repeat(257)),
        ];
        for (app_id, display_name) in bad_apps {
            let behavior = OpenBehavior::CustomApp {
                app_id: app_id.into(),
                display_name: display_name.into(),
            };
            assert_eq!(
                validate_open_behavior(&behavior),
                Err(WorkspaceError::InvalidName),
                "expected rejection for app_id={app_id:?}, display_name={display_name:?}"
            );
            let prefs = PreviewPrefsView {
                version: 1,
                default_mode: PreviewMode::Side,
                format_behaviors: BTreeMap::from([("pdf".into(), behavior.clone())]),
            };
            assert_eq!(
                store.preview_prefs_save(&s, &prefs),
                Err(WorkspaceError::InvalidName)
            );
            assert_eq!(
                prepare_external_open(&behavior, true, true),
                Err(ProjectError::InvalidName)
            );
            assert_eq!(
                prepare_external_open(&behavior, false, true),
                Err(ProjectError::InvalidName)
            );
        }

        // 扩展名不允许前导点、空串、非 ASCII 字母数字或超长。
        for bad_ext in ["", ".pdf", "pdf/sh", "a b", "文档", &"a".repeat(17)] {
            assert_eq!(
                normalize_extension(bad_ext),
                Err(WorkspaceError::InvalidName),
                "expected bad ext {bad_ext:?}"
            );
        }

        // 大小写冲突应被拒绝。
        let dup_prefs = PreviewPrefsView {
            version: 1,
            default_mode: PreviewMode::Side,
            format_behaviors: BTreeMap::from([
                ("pdf".into(), OpenBehavior::Builtin),
                ("PDF".into(), OpenBehavior::SystemDefault),
            ]),
        };
        assert_eq!(
            store.preview_prefs_save(&s, &dup_prefs),
            Err(WorkspaceError::DuplicateName)
        );

        // 超过 128 项应被拒绝。
        let mut too_many = BTreeMap::new();
        for i in 0..=MAX_FORMAT_BEHAVIORS {
            too_many.insert(format!("ext{i}"), OpenBehavior::Builtin);
        }
        assert_eq!(
            store.preview_prefs_save(
                &s,
                &PreviewPrefsView {
                    version: 1,
                    default_mode: PreviewMode::Side,
                    format_behaviors: too_many,
                }
            ),
            Err(WorkspaceError::CatalogLimit)
        );
    }

    #[test]
    fn external_open_never_launches_on_cancel_or_missing_target() {
        let custom = OpenBehavior::CustomApp {
            app_id: "com.apple.Preview".into(),
            display_name: "预览".into(),
        };

        // 用户取消时，无论何种合法打开方式均返回 Cancelled，绝不启动外部程序。
        for behavior in [
            &OpenBehavior::Builtin,
            &OpenBehavior::AskEachTime,
            &OpenBehavior::SystemDefault,
            &custom,
        ] {
            assert_eq!(
                prepare_external_open(behavior, false, true).unwrap(),
                ExternalOpenDecision::Cancelled
            );
        }

        assert_eq!(
            prepare_external_open(&OpenBehavior::Builtin, true, true).unwrap(),
            ExternalOpenDecision::UseBuiltin
        );
        assert_eq!(
            prepare_external_open(&OpenBehavior::AskEachTime, true, true).unwrap(),
            ExternalOpenDecision::PromptUser
        );
        assert_eq!(
            prepare_external_open(&OpenBehavior::SystemDefault, true, true).unwrap(),
            ExternalOpenDecision::Launch {
                plan: ExternalOpenPlan::SystemDefault
            }
        );
        assert_eq!(
            prepare_external_open(&custom, true, true).unwrap(),
            ExternalOpenDecision::Launch {
                plan: ExternalOpenPlan::CustomApp {
                    app_id: "com.apple.Preview".into(),
                    display_name: "预览".into(),
                }
            }
        );

        // 目标不在授权根内或已失效时拒绝启动。
        assert_eq!(
            prepare_external_open(&OpenBehavior::SystemDefault, true, false),
            Err(ProjectError::Root(BrowseError::StalePage))
        );
        assert_eq!(
            prepare_external_open(&custom, true, false),
            Err(ProjectError::Root(BrowseError::StalePage))
        );
    }

    #[test]
    fn copy_text_formats_exact_paths_and_blocks_traversal_and_private_dirs() {
        let root_dir = tempdir().unwrap();
        let root = root_dir.path();
        let segments = vec!["设计".into(), "图纸".into(), "总平面.dwg".into()];

        assert_eq!(
            format_copy_text(root, &segments, CopyKind::FileName).unwrap(),
            "总平面.dwg"
        );
        assert_eq!(
            format_copy_text(root, &segments, CopyKind::RelativePath).unwrap(),
            "设计/图纸/总平面.dwg"
        );
        assert_eq!(
            format_copy_text(root, &segments, CopyKind::FullPath).unwrap(),
            root.join("设计")
                .join("图纸")
                .join("总平面.dwg")
                .to_str()
                .unwrap()
        );

        // 拒绝空段、路径穿越、控制字符、反斜杠与私有目录。
        let invalid_segments: &[&[&str]] = &[
            &[],
            &[".."],
            &["设计", "..", "秘密.txt"],
            &["."],
            &["a/b.txt"],
            &["a\\b.txt"],
            &["bad\nname.txt"],
            &["bad\0name.txt"],
            &[".folderweave", "project.db"],
            &[".git", "config"],
            &[
                ".folderweave-upgrade-backup-11111111-1111-4111-8111-111111111111",
                "project.db",
            ],
        ];
        for bad in invalid_segments {
            let owned: Vec<String> = bad.iter().map(|s| (*s).to_owned()).collect();
            for kind in [
                CopyKind::FileName,
                CopyKind::RelativePath,
                CopyKind::FullPath,
            ] {
                assert_eq!(
                    format_copy_text(root, &owned, kind),
                    Err(ProjectError::InvalidName),
                    "expected InvalidName for {bad:?} ({kind:?})"
                );
            }
        }

        // 相对根路径或包含私有目录的根路径也被拒绝。
        assert_eq!(
            format_copy_text(Path::new("relative/root"), &segments, CopyKind::FullPath),
            Err(ProjectError::InvalidName)
        );
        assert_eq!(
            format_copy_text(&root.join(".folderweave"), &segments, CopyKind::FullPath),
            Err(ProjectError::InvalidName)
        );
    }
}
