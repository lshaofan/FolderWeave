//! 单次任务走继承的套接字，不传文件名、原件句柄、工作目录或账户环境。
//! 启动握手前由子进程复核访问限制；结束、崩溃、撤权、超时均由宿主回收。
use super::{parse, Document};
use crate::process::{only_standard_descriptors, resident_bytes};
use std::{
    io::{self, ErrorKind, Read, Write},
    os::{fd::AsFd, unix::net::UnixStream},
    sync::atomic::{AtomicUsize, Ordering},
    time::{Duration, Instant},
};

const LIMIT: usize = 20 * 1024 * 1024;
const UNSUPPORTED: u32 = u32::MAX;
const OVER_LIMIT: u32 = u32::MAX - 1;
const PROFILE: &str = r#"(version 1)
(deny default)
(allow process-exec (literal (param "EXE")))
(allow file-read* file-map-executable (literal (param "EXE")) (subpath "/System/Library") (subpath "/usr/lib"))
(allow file-read* (subpath "/usr/share/icu"))
(allow sysctl-read)
(allow file-read-data (literal "/"))"#;

fn serve(restricted: crate::word_template::PrivacyFilter) -> io::Result<()> {
    if std::env::var_os("FW_OFFICE_CHILD").is_none()
        || !matches!(std::fs::metadata("/Users"),Err(e) if e.kind()==ErrorKind::PermissionDenied)
        || !only_standard_descriptors()
    {
        return Err(ErrorKind::PermissionDenied.into());
    }
    let mut pipe = UnixStream::from(io::stderr().as_fd().try_clone_to_owned()?);
    pipe.write_all(b"FW28")?;
    let mut ext = [0u8; 8];
    pipe.read_exact(&mut ext)?;
    let ext = std::str::from_utf8(&ext)
        .map_err(|_| ErrorKind::InvalidData)?
        .trim_end_matches('\0');
    let mut len = [0u8; 4];
    pipe.read_exact(&mut len)?;
    let len = u32::from_be_bytes(len) as usize;
    if len > LIMIT {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; len];
    pipe.read_exact(&mut bytes)?;
    #[cfg(test)]
    match ext {
        "_fail" => return Err(ErrorKind::InvalidData.into()),
        "_stall" => loop {
            std::thread::park();
        },
        _ => {}
    }
    let reply = if ext == "docxform" {
        crate::word_template::worker(&bytes, restricted)?
    } else if matches!(ext, "psd" | "dxf") {
        match crate::technical::parse(ext, &bytes) {
            Ok(projected) => serde_json::to_vec(&projected)?,
            Err(e) => {
                return pipe.write_all(
                    &match e.kind() {
                        ErrorKind::OutOfMemory => OVER_LIMIT,
                        ErrorKind::InvalidInput => UNSUPPORTED,
                        _ => 0,
                    }
                    .to_be_bytes(),
                )
            }
        }
    } else {
        let Some(result) = parse(ext, &bytes) else {
            let supported_container = if bytes.starts_with(b"PK") {
                if let Ok(mut arc) = zip::ZipArchive::new(io::Cursor::new(&bytes)) {
                    if arc.len() > 4096
                        || (0..arc.len()).any(|i| {
                            arc.by_index_raw(i).is_ok_and(|file| {
                                file.name().ends_with(".xml") && file.size() > 8 * 1024 * 1024
                            })
                        })
                    {
                        return pipe.write_all(&OVER_LIMIT.to_be_bytes());
                    }
                    true
                } else {
                    false
                }
            } else {
                cfb::CompoundFile::open(io::Cursor::new(&bytes)).is_ok()
            };
            return pipe
                .write_all(&if supported_container { UNSUPPORTED } else { 0 }.to_be_bytes());
        };
        serde_json::to_vec(&result)?
    };
    if reply.len() > LIMIT {
        return pipe.write_all(&OVER_LIMIT.to_be_bytes());
    }
    pipe.write_all(&(reply.len() as u32).to_be_bytes())?;
    pipe.write_all(&reply)
}
pub fn worker() -> ! {
    // 独立预览器没有工作台隐私规则，不能单独批准模板导出。
    worker_with_filter(|_, _| true)
}
pub fn worker_with_filter(restricted: crate::word_template::PrivacyFilter) -> ! {
    std::process::exit(if serve(restricted).is_ok() { 0 } else { 77 })
}
static ACTIVE: AtomicUsize = AtomicUsize::new(0);
struct Slot;
impl Drop for Slot {
    fn drop(&mut self) {
        ACTIVE.fetch_sub(1, Ordering::Release);
    }
}
mod spawn;
pub fn isolated(
    ext: &str,
    bytes: &[u8],
    active: impl Fn() -> bool,
    test: bool,
) -> io::Result<Document> {
    exchange(ext, bytes, active, test)
}
pub(crate) fn exchange<T: serde::de::DeserializeOwned>(
    ext: &str,
    bytes: &[u8],
    active: impl Fn() -> bool,
    test: bool,
) -> io::Result<T> {
    if !active() {
        return Err(ErrorKind::Interrupted.into());
    }
    if bytes.len() > LIMIT {
        return Err(ErrorKind::OutOfMemory.into());
    }
    if ext.len() > 8 {
        return Err(ErrorKind::InvalidInput.into());
    }
    if ACTIVE
        .try_update(Ordering::AcqRel, Ordering::Acquire, |v| {
            (v < 4).then_some(v + 1)
        })
        .is_err()
    {
        return Err(ErrorKind::WouldBlock.into());
    }
    let _slot = Slot;
    let converted;
    let (ext, bytes) = if ext == "dwg" {
        converted = spawn::dwg::convert(bytes, &active)?;
        ("dxf", converted.as_slice())
    } else {
        (ext, bytes)
    };

    let (mut pipe, other) = UnixStream::pair()?;
    let tick = Some(Duration::from_millis(35));
    pipe.set_read_timeout(tick)?;
    pipe.set_write_timeout(tick)?;
    let job = spawn::start(other, test)?;
    let deadline = Instant::now() + Duration::from_secs(8);
    #[cfg(test)]
    let deadline = if ext == "_stall" {
        Instant::now() + Duration::from_millis(500)
    } else {
        deadline
    };
    let mut transfer = |v: &mut [u8], write: bool| -> io::Result<()> {
        let mut p = 0;
        while p < v.len() {
            if !active() {
                return Err(ErrorKind::Interrupted.into());
            }
            if Instant::now() > deadline {
                return Err(ErrorKind::TimedOut.into());
            }
            // 已退出的进程仍可能留下最后一帧。接收缓冲允许排空，但未能监测时不发送输入。
            let rss = resident_bytes(job.id());
            if rss.is_some_and(|n| n > 256 * 1024 * 1024) {
                return Err(ErrorKind::OutOfMemory.into());
            }
            if write && rss.is_none() {
                return Err(ErrorKind::Unsupported.into());
            }
            match if write {
                pipe.write(&v[p..])
            } else {
                pipe.read(&mut v[p..])
            } {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(n) => p += n,
                Err(e)
                    if matches!(
                        e.kind(),
                        ErrorKind::WouldBlock | ErrorKind::Interrupted | ErrorKind::TimedOut
                    ) =>
                {
                    if rss.is_none() {
                        return Err(ErrorKind::Unsupported.into());
                    }
                }
                Err(e) => return Err(e),
            }
        }
        Ok(())
    };
    let mut hello = [0; 4];
    transfer(&mut hello, false).map_err(|e| match e.kind() {
        ErrorKind::Interrupted | ErrorKind::TimedOut | ErrorKind::OutOfMemory => e,
        _ => ErrorKind::Unsupported.into(),
    })?;
    if hello != *b"FW28" {
        return Err(ErrorKind::Unsupported.into());
    }
    let mut header = [0; 12];
    header[..ext.len()].copy_from_slice(ext.as_bytes());
    header[8..].copy_from_slice(&(bytes.len() as u32).to_be_bytes());
    transfer(&mut header, true)?;
    for chunk in bytes.chunks(65536) {
        transfer(&mut chunk.to_vec(), true)?;
    }
    let mut len = [0u8; 4];
    transfer(&mut len, false)?;
    let len = match u32::from_be_bytes(len) {
        UNSUPPORTED => return Err(ErrorKind::InvalidInput.into()),
        OVER_LIMIT => return Err(ErrorKind::OutOfMemory.into()),
        n => n as usize,
    };
    if len == 0 || len > LIMIT {
        return Err(ErrorKind::InvalidData.into());
    }
    let mut buf = vec![0u8; len];
    transfer(&mut buf, false)?;
    if !active() {
        return Err(ErrorKind::Interrupted.into());
    }
    serde_json::from_slice(&buf).map_err(Into::into)
}
