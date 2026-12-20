//! 工作空间的本机界面偏好，不写入项目或资料卷。
use super::{Result, WorkspaceError, WorkspaceStore};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};

#[derive(Clone, Deserialize, Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Layout {
    directory_width: u16,
    detail_width: u16,
    collapsed: bool,
    bottom: Bottom,
    split: Split,
}

#[derive(Clone, Deserialize, Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Bottom {
    Fixed,
    Auto,
}

#[derive(Clone, Deserialize, Serialize, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
enum Split {
    Off,
    Horizontal,
    Vertical,
}

impl Layout {
    pub(super) fn validate(&self) -> Result<()> {
        if !(120..=1200).contains(&self.directory_width)
            || !(120..=1200).contains(&self.detail_width)
        {
            return Err(WorkspaceError::InvalidLayout);
        }
        Ok(())
    }
}

// WebView 用十进制字符串传递修订，避免 JavaScript 整数精度损失。
fn revision_text<S: serde::Serializer>(
    value: &u64,
    serializer: S,
) -> std::result::Result<S::Ok, S::Error> {
    serializer.collect_str(value)
}

#[derive(Serialize)]
pub struct LayoutView {
    #[serde(serialize_with = "revision_text")]
    pub revision: u64,
    pub layout: Option<Layout>,
}

#[derive(Serialize)]
pub struct Revision {
    #[serde(serialize_with = "revision_text")]
    pub revision: u64,
}

impl WorkspaceStore {
    pub fn layout_current(&mut self, session: &str, root: &str) -> Result<LayoutView> {
        self.validate(session)?;
        let empty = LayoutView {
            revision: 0,
            layout: None,
        };
        if !self.db.table_exists(None, "layouts_v1")? {
            return Ok(empty);
        }
        let row: Option<(u64, String)> = self.db.query_row(
            "SELECT revision, payload FROM layouts_v1 WHERE space_id=(SELECT active_id FROM selection) AND root_key=?1",
            [root], |r| Ok((r.get(0)?,r.get(1)?))).optional()?;
        let Some((revision, payload)) = row else {
            return Ok(empty);
        };
        let layout: Layout =
            serde_json::from_str(&payload).map_err(|_| WorkspaceError::InvalidLayout)?;
        layout.validate()?;
        Ok(LayoutView {
            revision,
            layout: Some(layout),
        })
    }

    pub fn layout_save(
        &mut self,
        session: &str,
        root: &str,
        expected: u64,
        layout: &Layout,
    ) -> Result<Revision> {
        self.validate(session)?;
        layout.validate()?;
        if expected >= i64::MAX as u64 {
            return Err(WorkspaceError::StaleRevision);
        }
        let payload = serde_json::to_string(layout).map_err(|_| WorkspaceError::InvalidLayout)?;
        let tx = self.db.transaction()?;
        tx.execute_batch(
            "CREATE TABLE IF NOT EXISTS layouts_v1 (
            space_id TEXT, root_key TEXT, revision INTEGER, payload TEXT,
            PRIMARY KEY (space_id,root_key))",
        )?;
        // 首次必须从 0 创建。旧标签不能覆盖另一窗口较新的偏好。
        let changed = if expected == 0 {
            tx.execute(
                "INSERT INTO layouts_v1 VALUES ((SELECT active_id FROM selection),?1,1,?2)
                ON CONFLICT(space_id,root_key) DO NOTHING",
                params![root, payload],
            )?
        } else {
            tx.execute(
                "UPDATE layouts_v1 SET payload=?1, revision=revision+1
                WHERE space_id=(SELECT active_id FROM selection) AND root_key=?2 AND revision=?3",
                params![payload, root, expected],
            )?
        };
        if changed != 1 {
            return Err(WorkspaceError::StaleRevision);
        }
        tx.commit()?;
        Ok(Revision {
            revision: expected + 1,
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saves_only_the_expected_layout_revision_and_isolates_spaces() {
        let home = tempfile::tempdir().unwrap();
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let view = store.current().unwrap();
        let s = &view.session;
        let edited: Layout =
            serde_json::from_str(include_str!("../../../../tests/layout-v1.json")).unwrap();
        assert_eq!(store.layout_current(s, "a").unwrap().revision, 0);
        assert_eq!(store.layout_save(s, "a", 0, &edited).unwrap().revision, 1);
        assert!(matches!(
            store.layout_save(s, "a", 0, &edited),
            Err(WorkspaceError::StaleRevision)
        ));
        assert!(store.layout_current(s, "b").unwrap().layout.is_none());
        let other = store.create(s, "设计").unwrap();
        assert!(store
            .layout_current(&other.session, "a")
            .unwrap()
            .layout
            .is_none());
        assert!(matches!(
            store.layout_save(s, "a", 1, &edited),
            Err(WorkspaceError::StaleSession)
        ));
        store.switch(&other.session, &view.active_id).unwrap();
        drop(store);
        let mut store = WorkspaceStore::open(home.path()).unwrap();
        let s = store.current().unwrap().session;
        assert_eq!(store.layout_current(&s, "a").unwrap().layout, Some(edited));
    }
}
