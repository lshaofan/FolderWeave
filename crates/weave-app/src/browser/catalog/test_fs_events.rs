//! 仅供 macOS 测试夹具同步原生文件事件。监听目标的现有父目录，允许目标尚不存在。
use notify::{event::ModifyKind, Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

fn observed<T>(path: &Path, check: impl FnMut(EventKind) -> bool, edit: impl FnOnce() -> T) -> T {
    let parent = path.parent().unwrap().canonicalize().unwrap();
    let target = parent.join(path.file_name().unwrap());
    observed_in(&parent, RecursiveMode::NonRecursive, check, || {
        (edit(), target)
    })
}

fn observed_in<T>(
    parent: &Path,
    mode: RecursiveMode,
    mut check: impl FnMut(EventKind) -> bool,
    edit: impl FnOnce() -> (T, PathBuf),
) -> T {
    // 恢复槽名由操作分配。先订阅再执行，缓存隔离目录中的通知，返回后只匹配真实槽名。
    let (send, receive) = mpsc::channel();
    let mut watcher = RecommendedWatcher::new(
        move |message: notify::Result<notify::Event>| {
            let _ = send.send(message);
        },
        Config::default().with_follow_symlinks(false),
    )
    .unwrap();
    watcher.watch(parent, mode).unwrap();
    let (result, target) = edit();
    // Darwin 可将 /tmp 和 /var 分别报告为 /private/tmp 和 /private/var。
    let alternate = target
        .strip_prefix("/private")
        .ok()
        .filter(|p| p.starts_with("tmp") || p.starts_with("var"))
        .map(|p| PathBuf::from("/").join(p));
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let remaining = deadline
            .checked_duration_since(Instant::now())
            .expect("未收到预期的目标变更事件");
        let event = receive
            .recv_timeout(remaining)
            .expect("未收到预期的目标变更事件")
            .unwrap();
        assert!(!event.need_rescan(), "测试事件丢失");
        if event
            .paths
            .iter()
            .any(|p| *p == target || Some(p) == alternate.as_ref())
            && check(event.kind)
        {
            return result;
        }
    }
}

/// 等到指定文件或目录的改名事件，可选已存在父目录下的源名或目标名。
pub fn after_rename<T>(path: &Path, edit: impl FnOnce() -> T) -> T {
    observed(
        path,
        |k| matches!(k, EventKind::Modify(ModifyKind::Name(_))),
        edit,
    )
}

/// 等到指定文件的内容写入事件，忽略迟到的新建目录和属性变更通知。
pub fn after_write<T>(path: &Path, edit: impl FnOnce() -> T) -> T {
    observed(
        path,
        |k| matches!(k, EventKind::Modify(ModifyKind::Data(_))),
        edit,
    )
}

/// 权限变化必须等到目标元数据事件送达，再发起下一次目录扫描。
pub fn after_metadata<T>(path: &Path, edit: impl FnOnce() -> T) -> T {
    observed(
        path,
        |k| matches!(k, EventKind::Modify(ModifyKind::Metadata(_))),
        edit,
    )
}

/// 删除后目标不必存在，仍以订阅时解析出的父目录和目标名匹配事件。
pub fn after_remove<T>(path: &Path, edit: impl FnOnce() -> T) -> T {
    observed(path, |k| matches!(k, EventKind::Remove(_)), edit)
}

/// 目录和链接只等待新名称出现，不要求写入文件内容。
pub fn after_create<T>(path: &Path, edit: impl FnOnce() -> T) -> T {
    observed(path, |k| matches!(k, EventKind::Create(_)), edit)
}

/// 创建并写入非空文件，要求同一个目标的两类通知都实际送达。
pub fn after_create_write<T>(path: &Path, edit: impl FnOnce() -> T) -> T {
    observed(path, created_and_written(), edit)
}

/// 订阅空的测试输出目录，操作返回后核对实际生成的恢复文件。
pub fn after_generated_write(parent: &Path, edit: impl FnOnce() -> PathBuf) -> PathBuf {
    after_generated_slot(parent, false, edit)
}

/// 目录没有数据写入通知，只匹配真实恢复槽创建事件。
pub fn after_generated_slot(
    parent: &Path,
    directory: bool,
    edit: impl FnOnce() -> PathBuf,
) -> PathBuf {
    let mut written = created_and_written();
    let parent = parent.canonicalize().unwrap();
    observed_in(
        &parent,
        RecursiveMode::Recursive,
        |kind| {
            if directory {
                matches!(kind, EventKind::Create(_))
            } else {
                written(kind)
            }
        },
        || {
            let path = edit();
            let target = path.canonicalize().unwrap();
            assert!(target.starts_with(&parent));
            (path, target)
        },
    )
}

fn created_and_written() -> impl FnMut(EventKind) -> bool {
    let (mut created, mut written) = (false, false);
    move |k| {
        created |= matches!(k, EventKind::Create(notify::event::CreateKind::File));
        written |= matches!(k, EventKind::Modify(ModifyKind::Data(_)));
        created && written
    }
}

#[test]
fn real_mac_events_distinguish_paths_and_operations() {
    use std::fs;
    let root = tempfile::tempdir().unwrap();
    let file = root.path().join("目标.txt");
    after_create_write(&file, || {
        fs::write(root.path().join("邻件.txt"), b"other").unwrap();
        fs::write(&file, b"test").unwrap()
    });
    after_write(&file, || fs::write(&file, b"edit").unwrap());
    after_remove(&file, || fs::remove_file(&file).unwrap());
    let dir = root.path().join("目录");
    let moved = root.path().join("新目录");
    after_create(&dir, || fs::create_dir(&dir).unwrap());
    after_rename(&moved, || fs::rename(dir, &moved).unwrap());
    after_remove(&moved, || fs::remove_dir(moved.clone()).unwrap());
}
