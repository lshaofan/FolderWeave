//! 与桌面宿主无关的启动协议。
pub mod annotations;
pub mod archive;
pub mod backup;
pub mod browser;
pub mod crypto;
pub mod delivery;
pub mod diagnostics;
pub mod exchange;
pub mod file_ops;
pub mod first_save;
mod git;
pub mod graph;
pub mod health;
pub mod inbox;
pub mod knowledge;
pub mod library;
pub mod metadata;
pub mod offline_upgrade;
pub mod organization;
pub mod output_guard;
pub mod overview;
pub mod platform_suite;
pub mod preview_prefs;
pub mod pro_index;
pub mod project;
pub mod reserved_api;
mod safe_fs;
pub mod search;
pub mod sharing;
pub mod smart;
pub mod snapshot_policy;
pub mod snapshots;
pub mod templates;
pub mod upgrade;
pub mod work;
pub mod workspace;
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct HostInfo {
    protocol: u32,
    version: &'static str,
    capabilities: &'static [&'static str],
}

#[derive(Clone, Debug, Serialize)]
pub struct HostError {
    code: &'static str,
}

pub fn handshake(protocol: u32) -> Result<HostInfo, HostError> {
    if protocol != 1 {
        return Err(HostError {
            code: "INCOMPATIBLE_HOST",
        });
    }
    Ok(HostInfo {
        protocol,
        version: env!("CARGO_PKG_VERSION"),
        #[cfg(any(target_os = "windows", target_os = "macos"))]
        capabilities: &[
            "sample",
            "workspace",
            "folder",
            "project",
            "migration",
            "ignore",
            "layout",
            "sharing",
            "organization",
            "spaceFile",
            "catalog",
            "metadata",
            "search",
            "overview",
            "smart",
            "graph",
            "inbox",
            "graphSearch",
            "directoryLinks",
            "identity",
            "tasks",
            "fileReview",
            "versions",
            "rename",
            "hub",
        ],
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        capabilities: &["sample", "workspace"],
    })
}

/// 计算字节切片的 SHA-256 小写十六进制摘要（供本地数据包完整性校验使用）。
pub fn sha256_hex(data: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = Sha256::digest(data);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(HEX[(byte >> 4) as usize] as char);
        out.push(HEX[(byte & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::handshake;

    #[test]
    fn exposes_only_available_actions() {
        let host = serde_json::to_value(handshake(1).unwrap()).unwrap();
        let mut expected = vec!["sample", "workspace"];
        if cfg!(any(target_os = "windows", target_os = "macos")) {
            expected.extend([
                "folder",
                "project",
                "migration",
                "ignore",
                "layout",
                "sharing",
                "organization",
                "spaceFile",
                "catalog",
                "metadata",
                "search",
                "overview",
                "smart",
                "graph",
                "inbox",
                "graphSearch",
                "directoryLinks",
                "identity",
                "tasks",
                "fileReview",
                "versions",
                "rename",
                "hub",
            ]);
        }
        assert_eq!(
            host,
            serde_json::json!({
                "protocol": 1, "version": env!("CARGO_PKG_VERSION"), "capabilities": expected
            })
        );
    }

    #[test]
    fn computes_standard_sha256_hex() {
        assert_eq!(
            super::sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            super::sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn rejects_unknown_protocol() {
        assert_eq!(
            serde_json::to_value(handshake(2).unwrap_err()).unwrap(),
            serde_json::json!({"code":"INCOMPATIBLE_HOST"})
        );
    }
}

#[cfg(test)]
mod desktop_contract {
    use super::browser::{BrowseError, FolderEntry, FolderPage};
    use super::workspace::{AccessMode, Workspace, WorkspaceError, WorkspaceView};
    use serde_json::{json, Value};

    #[test]
    fn shares_workspace_and_folder_wire_examples_with_react() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/desktop-v1.json")).unwrap();
        let workspace = WorkspaceView {
            session: "s1".into(),
            active_id: "a".into(),
            mode: AccessMode::Organize,
            spaces: vec![Workspace {
                id: "a".into(),
                name: "工作室".into(),
            }],
        };
        let folder = FolderPage {
            show_ignored: false,
            git: None,
            storage_hint: super::browser::StorageHint::Project,
            cursor: "p".into(),
            breadcrumbs: vec!["文档".into()],
            page: 1,
            has_next: true,
            entries: vec![FolderEntry {
                git_status: None,
                id: "f".into(),
                name: "合同".into(),
                kind: "folder",
                size: None,
            }],
        };
        use super::browser::{GitStatus, RepositoryKind, RepositoryView, StorageHint};
        let repo = FolderPage {
            show_ignored: false,
            git: Some(RepositoryView {
                kind: RepositoryKind::Repository,
                branch: Some("feature/docs".into()),
                show_ignored: false,
                can_authorize: false,
            }),
            storage_hint: StorageHint::Private,
            cursor: "git1".into(),
            breadcrumbs: vec!["代码".into()],
            page: 1,
            has_next: false,
            entries: vec![FolderEntry {
                git_status: Some(GitStatus::Modified),
                id: "r".into(),
                name: "说明.md".into(),
                kind: "file",
                size: Some(42),
            }],
        };
        assert_eq!(
            json!({
                "repository":repo,
                "workspace":workspace, "folder":folder,
                "expired":WorkspaceError::StaleSession, "offline":BrowseError::VolumeOffline
            }),
            fixture
        );
    }
}
