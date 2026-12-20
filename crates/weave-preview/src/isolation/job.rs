use super::supervisor::{Limits, Signal, Stop, Supervisor};
use super::{hello, receive, send, Message};
use std::{
    fs::File,
    io,
    os::{fd::OwnedFd, unix::net::UnixStream},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};

pub(super) struct Job {
    monitor: Supervisor,
    channel: UnixStream,
    cancelled: Arc<AtomicBool>,
    reading: Option<mpsc::Sender<u8>>,
}

pub(super) struct Cancellation {
    sender: mpsc::Sender<Signal>,
    cancelled: Arc<AtomicBool>,
}

impl Cancellation {
    pub(super) fn cancel(&self) {
        self.cancelled.store(true, Ordering::Release);
        let _ = self.sender.send(Signal::Cancel);
    }
}

impl Job {
    pub(super) fn start(input: File) -> io::Result<Self> {
        Self::with_limits(input, Limits::default())
    }
    pub(super) fn with_limits(input: File, limits: Limits) -> io::Result<Self> {
        use std::os::fd::AsRawFd;
        crate::require_isolation()?;
        // SAFETY: input 在调用期间保持打开，F_GETFL 不接收附加参数。
        let flags = unsafe { libc::fcntl(input.as_raw_fd(), libc::F_GETFL) };
        if flags < 0 || flags & libc::O_ACCMODE != libc::O_RDONLY || !input.metadata()?.is_file() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let exe = std::env::current_exe()?.canonicalize()?;
        let task = tempfile::Builder::new().prefix("织档. 解析 ").tempdir()?;
        let cwd = task.path().canonicalize()?.join("task");
        std::fs::create_dir(&cwd)?;
        std::fs::write(task.path().join("neighbor"), b"untouched")?;
        let (channel, other) = UnixStream::pair()?;
        channel.set_read_timeout(Some(Duration::from_secs(5)))?;
        let child = Command::new("/usr/bin/sandbox-exec")
            .env_clear()
            .env("TMPDIR", &cwd)
            .env("WEAVE_RESTRICTED", "1")
            .current_dir(&cwd)
            .arg("-D")
            .arg(format!("EXE={}", exe.display()))
            .arg("-D")
            .arg(format!("TASK={}", cwd.display()))
            .arg("-D")
            .arg(format!("REPORT={}", cwd.join("report").display()))
            .args(["-p", include_str!("profile.sb")])
            .arg(&exe)
            .args([
                "--exact",
                "isolation::worker::restricted_reader",
                "--nocapture",
            ])
            .stdin(input)
            .stdout(Stdio::null())
            .stderr(Stdio::from(OwnedFd::from(other)))
            .spawn()?;
        let mut job = Self {
            monitor: Supervisor::start(child, task, limits),
            channel,
            cancelled: Arc::new(AtomicBool::new(false)),
            reading: None,
        };
        if receive(&mut job.channel)? != hello() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        job.monitor
            .sender
            .send(Signal::Idle)
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(job)
    }
    pub(super) fn pid(&self) -> u32 {
        self.monitor.pid
    }
    pub(super) fn root(&self) -> &std::path::Path {
        &self.monitor.root
    }
    pub(super) fn wait(mut self) -> Stop {
        self.monitor.wait()
    }
    fn request(&mut self, message: Message) -> io::Result<Message> {
        if self.cancelled.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let result = self.exchange(message);
        if self.cancelled.load(Ordering::Acquire) {
            return Err(io::ErrorKind::Interrupted.into());
        }
        // 传输错误或协议失步后不能复用通道。同步等到进程和目录都已回收。
        if result.is_err() {
            let _ = self.monitor.sender.send(Signal::Protocol);
            self.monitor.wait();
        }
        result
    }
    fn exchange(&mut self, message: Message) -> io::Result<Message> {
        self.monitor
            .sender
            .send(Signal::Active)
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        let trigger = matches!(message, Message::Trigger(_));
        let page = match message {
            Message::Page(n) => Some(n),
            _ => None,
        };
        send(&mut self.channel, message)?;
        if let Some(n) = page {
            if receive(&mut self.channel)? != Message::Reading(n) {
                return Err(io::ErrorKind::InvalidData.into());
            }
            if let Some(sender) = &self.reading {
                let _ = sender.send(n);
            }
        }
        let result = receive(&mut self.channel)?;
        if trigger {
            return if result == Message::Started {
                Ok(result)
            } else {
                Err(io::ErrorKind::InvalidData.into())
            };
        }
        match (page, &result) {
            (_, Message::Invalid) | (None, Message::Restricted) => {}
            (Some(n), Message::Text { page, text }) if n == *page && !text.trim().is_empty() => {}
            _ => return Err(io::ErrorKind::InvalidData.into()),
        }
        self.monitor
            .sender
            .send(Signal::Idle)
            .map_err(|_| io::ErrorKind::BrokenPipe)?;
        Ok(result)
    }
    pub(super) fn trigger(&mut self, fault: super::Fault) -> io::Result<()> {
        self.request(Message::Trigger(fault))?;
        Ok(())
    }
    pub(super) fn cancellation(&self) -> Cancellation {
        Cancellation {
            sender: self.monitor.sender.clone(),
            cancelled: self.cancelled.clone(),
        }
    }

    pub(super) fn observe_pages(&mut self) -> mpsc::Receiver<u8> {
        let (sender, receiver) = mpsc::channel();
        self.reading = Some(sender);
        receiver
    }
    pub(super) fn probe(&mut self, port: u16) -> io::Result<()> {
        if self.request(Message::Probe(port))? != Message::Restricted {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        Ok(())
    }
    pub(super) fn page(&mut self, index: u8) -> io::Result<String> {
        if !(1..=2).contains(&index) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        match self.request(Message::Page(index))? {
            Message::Text { text, .. } => Ok(text),
            _ => Err(io::ErrorKind::InvalidData.into()),
        }
    }
}
