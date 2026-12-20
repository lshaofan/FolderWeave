use super::{CatalogError, Result};
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver},
        Arc, Mutex,
    },
    time::Duration,
};

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::{subscribe, Subscription};

#[cfg(not(windows))]
type Subscription = notify::RecommendedWatcher;

#[cfg(not(windows))]
fn subscribe(path: &Path, changed: impl Fn(bool) + Send + 'static) -> Result<Subscription> {
    use notify::{Config, EventKind, RecursiveMode, Watcher};
    let mut watcher = Subscription::new(
        move |event: notify::Result<notify::Event>| {
            if event
                .as_ref()
                .is_ok_and(|e| matches!(e.kind, EventKind::Access(_)) && !e.need_rescan())
            {
                return;
            }
            changed(event.is_err());
        },
        Config::default().with_follow_symlinks(false),
    )
    .map_err(|_| CatalogError::WatchFailed)?;
    watcher
        .watch(path, RecursiveMode::Recursive)
        .map_err(|_| CatalogError::WatchFailed)?;
    Ok(watcher)
}
pub(super) type Signal = Arc<dyn Fn() + Send + Sync>;

// 事件只表示“整根需要重查”。一个脏位合并任意多次通知，队列满、内核溢出与普通改名同样重扫。
// 从不解引用事件携带的路径。只有在真实订阅成功后才允许枚举。
pub(super) struct Watch {
    _subscription: Subscription,
    broken: Arc<AtomicBool>,
    callback: Arc<Mutex<Option<Signal>>>,
    pub root: String,
    dirty: Arc<AtomicBool>,
    wake: Receiver<()>,
}

impl Watch {
    pub fn new(root: String, path: &Path, on_change: Option<Signal>) -> Result<Self> {
        let dirty = Arc::new(AtomicBool::new(false));
        let flag = dirty.clone();
        let (signal, wake) = mpsc::sync_channel(1);
        let broken = Arc::new(AtomicBool::new(false));
        let error = broken.clone();
        let callback = Arc::new(Mutex::new(on_change));
        let listener = callback.clone();
        let subscription = subscribe(path, move |failed| {
            if failed {
                error.store(true, Ordering::Release);
            }
            if !flag.swap(true, Ordering::AcqRel) {
                let _ = signal.try_send(());
                let notify = listener.lock().ok().and_then(|slot| slot.clone());
                if let Some(notify) = notify {
                    notify();
                }
            }
        })?;
        Ok(Self {
            _subscription: subscription,
            broken,
            callback,
            root,
            dirty,
            wake,
        })
    }
    pub fn update(&self, signal: Option<Signal>) -> Result<()> {
        *self
            .callback
            .lock()
            .map_err(|_| CatalogError::WatchFailed)? = signal;
        Ok(())
    }
    pub fn reset(&self) {
        let _ = self.wake.try_recv();
        self.dirty.store(false, Ordering::Release);
    }
    pub fn broken(&self) -> bool {
        self.broken.load(Ordering::Acquire)
    }
    pub fn dirty(&self) -> bool {
        self.dirty.load(Ordering::Acquire)
    }
    pub fn wait(&self, timeout: Duration) -> bool {
        self.dirty() || self.wake.recv_timeout(timeout).is_ok() || self.dirty()
    }
}
