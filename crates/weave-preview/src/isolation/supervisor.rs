use std::{
    path::PathBuf,
    process::Child,
    sync::mpsc::{self, Receiver, RecvTimeoutError, Sender},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
use tempfile::TempDir;

pub(super) struct Limits {
    pub idle: Duration,
    pub time: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            idle: Duration::from_secs(4),
            time: Duration::from_secs(8),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Stop {
    Protocol,
    MonitorUnavailable,
    Memory,
    Cancelled,
    Idle,
    Timeout,
    Crashed,
    CleanupFailed,
}

pub(super) enum Signal {
    Protocol,
    Active,
    Idle,
    Cancel,
}

pub(super) struct Supervisor {
    pub pid: u32,
    pub root: PathBuf,
    pub sender: Sender<Signal>,
    handle: Option<JoinHandle<Stop>>,
    stopped: Option<Stop>,
}

impl Supervisor {
    pub fn start(child: Child, task: TempDir, limits: Limits) -> Self {
        let pid = child.id();
        let root = task.path().to_owned();
        let (sender, receiver) = mpsc::channel();
        let mut guard = Guard {
            child,
            task: Some(task),
        };
        let handle = Some(thread::spawn(move || {
            let reason = guard.supervise(receiver, limits);
            if guard.close() {
                reason
            } else {
                Stop::CleanupFailed
            }
        }));
        Self {
            pid,
            root,
            sender,
            handle,
            stopped: None,
        }
    }
    pub fn wait(&mut self) -> Stop {
        if let Some(reason) = self.stopped {
            return reason;
        }
        let reason = self.handle.take().unwrap().join().unwrap();
        self.stopped = Some(reason);
        reason
    }
}

impl Drop for Supervisor {
    fn drop(&mut self) {
        if let Some(handle) = self.handle.take() {
            let _ = self.sender.send(Signal::Cancel);
            let _ = handle.join();
        }
    }
}

// 监护线程持有子进程和目录，先终止并回收进程，最后移除目录。
struct Guard {
    child: Child,
    task: Option<TempDir>,
}

impl Guard {
    fn supervise(&mut self, receiver: Receiver<Signal>, limits: Limits) -> Stop {
        let end = Instant::now() + limits.time;
        let mut idle = None;
        loop {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return Stop::Crashed;
            }
            match resident_bytes(self.child.id()) {
                Some(rss) if rss > 32 * 1024 * 1024 => return Stop::Memory,
                None if matches!(self.child.try_wait(), Ok(None)) => {
                    return Stop::MonitorUnavailable
                }
                None => return Stop::Crashed,
                _ => {}
            }
            let now = Instant::now();
            if now >= end {
                return Stop::Timeout;
            }
            if idle.is_some_and(|t| now >= t) {
                return Stop::Idle;
            }
            let tick = Duration::from_millis(10);
            match receiver.recv_timeout(tick) {
                Ok(Signal::Protocol) => return Stop::Protocol,
                Ok(Signal::Cancel) | Err(RecvTimeoutError::Disconnected) => return Stop::Cancelled,
                Ok(Signal::Active) => idle = None,
                Ok(Signal::Idle) => idle = Some(Instant::now() + limits.idle),
                Err(RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn close(&mut self) -> bool {
        let Some(task) = self.task.take() else {
            return true;
        };
        let _ = self.child.kill();
        self.child.wait().is_ok() && task.close().is_ok()
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.close();
    }
}

fn resident_bytes(pid: u32) -> Option<u64> {
    let mut info = std::mem::MaybeUninit::<libc::proc_taskinfo>::uninit();
    let size = std::mem::size_of::<libc::proc_taskinfo>() as i32;
    // SAFETY: 传入该查询规定的缓冲区类型和长度，仅在完整填充后读取。
    unsafe {
        let actual = libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDTASKINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        );
        (actual == size).then(|| info.assume_init().pti_resident_size)
    }
}
