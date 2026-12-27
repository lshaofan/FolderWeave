//! 只比较显式选定的两份目录记录，不保存正文或据此合并身份。
use super::{catalog::records::Record, search::SearchReader, Browser};
use crate::{
    project::ProjectError::{self, IdentityChanged},
    safe_fs,
    workspace::WorkspaceStore,
};
use cap_fs_ext::MetadataExt;
use cap_std::fs::{Dir, File, Metadata};
use std::{ffi::OsStr, io::Read};

type CompareResult<T> = Result<T, ProjectError>;

const MAX_BYTES: u64 = 64 * 1024 * 1024;

// 不区分大小写或 Unicode 规范形式的卷可能仍能按旧名打开。只核对目录项，不跟随别名。
pub(super) fn exact_name(dir: &Dir, name: &OsStr, remaining: &mut usize) -> bool {
    exact_name_with(dir, name, remaining, || true).unwrap_or(false)
}

// 路径分段核对也可能遇到十万项父目录。None 表示调用方已撤销本次读取。
pub(super) fn exact_name_with(
    dir: &Dir,
    name: &OsStr,
    remaining: &mut usize,
    mut active: impl FnMut() -> bool,
) -> Option<bool> {
    let Ok(mut entries) = dir.entries() else {
        return Some(false);
    };
    while *remaining > 0 {
        if !active() {
            return None;
        }
        let Some(Ok(entry)) = entries.next() else {
            return Some(false);
        };
        *remaining -= 1;
        if entry.file_name() == name {
            return Some(true);
        }
    }
    Some(false)
}

fn ensure_active(active: &dyn Fn() -> bool) -> Result<(), ProjectError> {
    active().then_some(()).ok_or(IdentityChanged)
}

fn same_bytes(
    mut a: &File,
    mut b: &File,
    mut size: u64,
    active: &dyn Fn() -> bool,
) -> Result<bool, ProjectError> {
    let mut left = [0; 32 * 1024];
    let mut right = [0; 32 * 1024];
    while size != 0 {
        let len = size.min(left.len() as u64) as usize;
        ensure_active(active)?;
        a.read_exact(&mut left[..len])
            .map_err(|_| IdentityChanged)?;
        ensure_active(active)?;
        b.read_exact(&mut right[..len])
            .map_err(|_| IdentityChanged)?;
        if left[..len] != right[..len] {
            return Ok(false);
        }
        size -= len as u64;
    }
    Ok(true)
}

impl Browser {
    pub(crate) fn prepare_compare(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
        catalog_revision: &str,
        source: Record,
        target: Record,
    ) -> CompareResult<impl FnOnce(&dyn Fn() -> bool) -> CompareResult<bool> + Send + 'static> {
        // 上层已从当前会话、根和修订的目录中唯一选出两个 ID。
        if source.entry.id == target.entry.id || source.identity == target.identity {
            return Err(IdentityChanged);
        }
        let reader = self
            .search_reader(store, session, catalog_revision)
            .map_err(|_| IdentityChanged)?;
        if self
            .temporary
            .lock()
            .map_err(|_| IdentityChanged)?
            .is_some()
        {
            return Err(ProjectError::ReadOnly);
        }
        let volume = self.root.dir_metadata().map_err(|_| IdentityChanged)?.dev();
        // 仅捕获已授权的目录读取器和证据，原件的目录枚举、打开与读取都在宿主释放锁后进行。
        Ok(move |active: &dyn Fn() -> bool| {
            compare_files(&reader, volume, &source, &target, active)
        })
    }

    pub(crate) fn snapshot_source(
        &self,
        store: &mut WorkspaceStore,
        session: &str,
        catalog_revision: &str,
    ) -> CompareResult<(SearchReader, u64)> {
        let reader = self
            .search_reader(store, session, catalog_revision)
            .map_err(|_| IdentityChanged)?;
        if self
            .temporary
            .lock()
            .map_err(|_| IdentityChanged)?
            .is_some()
        {
            return Err(ProjectError::ReadOnly);
        }
        let volume = self.root.dir_metadata().map_err(|_| IdentityChanged)?.dev();
        Ok((reader, volume))
    }
}

fn compare_files(
    reader: &SearchReader,
    volume: u64,
    source: &Record,
    target: &Record,
    active: &dyn Fn() -> bool,
) -> Result<bool, ProjectError> {
    let check = |record: &Record, meta: &Metadata| {
        if meta.dev() != volume
            || record.entry.size != Some(meta.len())
            || !record.file_stamp().is_some_and(|stamp| stamp.matches(meta))
        {
            return Err(IdentityChanged);
        }
        Ok(())
    };
    let open = |record: &Record| {
        if record.hidden
            || !record.available
            || record.links != 1
            || !record.identity.reliable()
            || record.entry.kind != "file"
            || !matches!(record.entry.state.as_str(), "present" | "review")
        {
            return Err(IdentityChanged);
        }
        let name = record.entry.path.last().ok_or(IdentityChanged)?;
        ensure_active(active)?;
        let dir = reader
            .parent(&record.entry.path, true)
            .map_err(|_| IdentityChanged)?;
        ensure_active(active)?;
        let (file, meta) = safe_fs::open_file(&dir, name.as_ref()).map_err(|_| IdentityChanged)?;
        check(record, &meta)?;
        Ok((file, meta.len()))
    };
    let (a, first) = open(source)?;
    let (b, second) = open(target)?;
    if first.max(second) > MAX_BYTES {
        return Err(ProjectError::CompareLimit);
    }
    let equal = first == second && same_bytes(&a, &b, first, active)?;
    // 两个原句柄及其当前位置都要复核。改名替换后旧句柄的内容仍可能稳定。
    for (record, file) in [(source, a), (target, b)] {
        check(record, &file.metadata().map_err(|_| IdentityChanged)?)?;
        open(record)?;
    }
    Ok(equal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::{
        catalog::{Catalog, CatalogError},
        StorageHint,
    };
    use crate::first_save::file_review::View;
    use std::{fs, path::Path};

    struct Sample {
        browser: Browser,
        store: WorkspaceStore,
        session: String,
        view: View,
        _home: tempfile::TempDir,
    }

    impl Sample {
        fn scan(path: &Path) -> Self {
            let home = tempfile::tempdir().unwrap();
            let mut store = WorkspaceStore::open(home.path()).unwrap();
            let session = store.current().unwrap().session;
            let (browser, page) = Browser::open(path).unwrap();
            store
                .project_scope(&session)
                .unwrap()
                .save(
                    &browser,
                    &page.cursor,
                    "合成资料",
                    StorageHint::Project,
                    false,
                )
                .unwrap();
            let mut catalog = Catalog::default();
            for attempt in 0..3 {
                let scanned = catalog
                    .begin(&browser, &mut store, &session)
                    .unwrap()
                    .run()
                    .unwrap();
                match catalog.commit(scanned, &browser, &mut store, &session) {
                    Err(CatalogError::RescanRequired) if attempt < 2 => continue,
                    result => {
                        result.unwrap();
                        let view = store.file_review(&session, &browser, &page.cursor).unwrap();
                        return Self {
                            browser,
                            store,
                            session,
                            view,
                            _home: home,
                        };
                    }
                }
            }
            unreachable!()
        }

        fn id(&self, path: &str) -> &str {
            &self
                .view
                .items
                .iter()
                .find(|r| r.path.join("/") == path)
                .unwrap()
                .id
        }

        fn compare(&mut self, left: &str, right: &str) -> Result<bool, ProjectError> {
            let source = self.id(left).to_owned();
            let target = self.id(right).to_owned();
            self.compare_ids(&source, &target)
        }

        fn compare_ids(&mut self, source: &str, target: &str) -> Result<bool, ProjectError> {
            self.store
                .file_compare(
                    &self.session,
                    &self.browser,
                    self.browser.cursor(),
                    &self.view.revision,
                    source,
                    target,
                )
                .map(|result| result.same_content)
        }
    }

    #[test]
    fn compares_binary_copies_without_modifying_originals() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::create_dir(dir.join("归档")).unwrap();
        let source = dir.join("样本");
        let copy = dir.join("归档/副本");
        let bytes = vec![0; 131_073];
        fs::write(&source, &bytes).unwrap();
        fs::copy(&source, &copy).unwrap();
        let mut modified = bytes.clone();
        *modified.last_mut().unwrap() = 1;
        fs::write(dir.join("不同"), modified).unwrap();
        let stamp = |p: &Path| fs::metadata(p).unwrap().modified().unwrap();
        let before = (stamp(&source), stamp(&copy));
        let mut sample = Sample::scan(dir);
        assert_eq!(sample.compare("样本", "归档/副本"), Ok(true));
        assert_eq!(sample.compare("归档/副本", "不同"), Ok(false));
        assert_eq!(fs::read(&source).unwrap(), bytes);
        assert_eq!(fs::read(&copy).unwrap(), bytes);
        assert_eq!(before, (stamp(&source), stamp(&copy)));
    }

    #[test]
    fn rechecks_parent_identity_even_if_the_same_file_moves_back() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::create_dir(dir.join("子目录")).unwrap();
        fs::write(dir.join("原件"), "一").unwrap();
        fs::write(dir.join("子目录/副本"), "一").unwrap();
        let mut sample = Sample::scan(dir);
        fs::rename(dir.join("子目录"), dir.join("旧目录")).unwrap();
        fs::create_dir(dir.join("子目录")).unwrap();
        fs::rename(dir.join("旧目录/副本"), dir.join("子目录/副本")).unwrap();
        assert_eq!(sample.compare("原件", "子目录/副本"), Err(IdentityChanged));
    }

    #[test]
    fn rejects_new_hard_links_and_same_size_replacements() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::write(dir.join("原件"), "一").unwrap();
        fs::write(dir.join("副本"), "一").unwrap();
        let mut sample = Sample::scan(dir);
        fs::hard_link(dir.join("副本"), dir.join("硬链接")).unwrap();
        assert_eq!(sample.compare("原件", "副本"), Err(IdentityChanged));
        fs::rename(dir.join("副本"), dir.join("旧副本")).unwrap();
        fs::write(dir.join("副本"), "一").unwrap();
        assert_eq!(sample.compare("原件", "副本"), Err(IdentityChanged));
    }

    #[test]
    fn oversized_files_do_not_produce_a_misleading_comparison() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::write(dir.join("空文件"), []).unwrap();
        fs::File::create(dir.join("超限"))
            .unwrap()
            .set_len(64 * 1024 * 1024 + 1)
            .unwrap();
        let mut sample = Sample::scan(dir);
        assert_eq!(
            sample.compare("空文件", "超限"),
            Err(ProjectError::CompareLimit)
        );
        assert_eq!(
            sample.compare("超限", "空文件"),
            Err(ProjectError::CompareLimit)
        );
    }

    #[test]
    fn rejects_foreign_ids_paths_and_newly_ignored_files() {
        let root = tempfile::tempdir().unwrap();
        let foreign = tempfile::tempdir().unwrap();
        for dir in [root.path(), foreign.path()] {
            fs::write(dir.join("A"), []).unwrap();
            fs::write(dir.join("B"), []).unwrap();
        }
        let mut sample = Sample::scan(root.path());
        let other = Sample::scan(foreign.path());
        let a = sample.id("A").to_owned();
        assert_eq!(sample.compare("A", "B"), Ok(true));
        assert!(sample.compare_ids(&a, other.id("B")).is_err());
        assert!(sample.compare_ids(&a, "../B").is_err());
        fs::write(root.path().join(".gitignore"), "B").unwrap();
        assert!(sample.compare("A", "B").is_err());
    }

    #[cfg(unix)]
    #[test]
    fn refuses_a_symlink_to_a_file_moved_outside_the_root() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let old = root.path().join("B");
        let new = outside.path().join("B");
        fs::write(root.path().join("A"), "test").unwrap();
        fs::write(&old, "test").unwrap();
        let mut sample = Sample::scan(root.path());
        fs::rename(&old, &new).unwrap();
        std::os::unix::fs::symlink(&new, &old).unwrap();
        assert!(sample.compare("A", "B").is_err());
    }

    #[test]
    fn temporary_project_copies_cannot_reuse_the_original_selection() {
        let root = tempfile::tempdir().unwrap();
        let copy = tempfile::tempdir().unwrap();
        for name in ["A", "B"] {
            fs::write(root.path().join(name), "text").unwrap();
            fs::write(copy.path().join(name), "text").unwrap();
        }
        let mut sample = Sample::scan(root.path());
        fs::create_dir(copy.path().join(".folderweave")).unwrap();
        for path in [".folderweave/project.json", ".folderweave/project.db"] {
            fs::copy(root.path().join(path), copy.path().join(path)).unwrap();
        }
        sample.browser = Browser::open(copy.path()).unwrap().0;
        assert_eq!(sample.compare("A", "B"), Err(ProjectError::ReadOnly));
    }

    #[test]
    fn refuses_stale_spelling_even_on_case_insensitive_volumes() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::write(dir.join("A"), "text").unwrap();
        fs::write(dir.join("B"), "text").unwrap();
        let mut sample = Sample::scan(dir);
        fs::rename(dir.join("B"), dir.join("b")).unwrap();
        assert!(sample.compare("A", "B").is_err());
    }

    #[test]
    fn preparation_defers_opening_originals_until_the_comparison_worker_runs() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::write(dir.join("A"), "text").unwrap();
        fs::write(dir.join("B"), "text").unwrap();
        let mut sample = Sample::scan(dir);
        let (revision, payload) = sample
            .store
            .catalog_base(&sample.session, &sample.browser.root_key().unwrap())
            .unwrap();
        let mut records: Vec<Record> = serde_json::from_slice(&payload).unwrap();
        // 准备阶段只捕获已授权的读取上下文。原件已离位，必须在执行时拒绝。
        fs::rename(dir.join("B"), dir.join("C")).unwrap();
        let compare = sample
            .browser
            .prepare_compare(
                &mut sample.store,
                &sample.session,
                &revision.to_string(),
                records.pop().unwrap(),
                records.pop().unwrap(),
            )
            .unwrap();
        assert_eq!(
            std::thread::spawn(move || compare(&|| true))
                .join()
                .unwrap(),
            Err(IdentityChanged)
        );
    }
}
