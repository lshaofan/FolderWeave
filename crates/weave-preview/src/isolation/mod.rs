mod job;
mod supervisor;
mod worker;

use job::Job;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    process::Command,
    time::Duration,
};
use supervisor::{Limits, Stop};
use tempfile::TempDir;

#[derive(Serialize, Deserialize, Debug, PartialEq)]
enum Fault {
    Crash,
    Hang,
    HangNextPage,
    BrokenFrame,
    Memory,
}

#[derive(Serialize, Deserialize, Debug, PartialEq)]
enum Message {
    Trigger(Fault),
    Started,
    Hello { v: u8, arch: String, format: String },
    Page(u8),
    Reading(u8),
    Text { page: u8, text: String },
    Probe(u16),
    Restricted,
    Invalid,
}

fn hello() -> Message {
    Message::Hello {
        v: 1,
        arch: std::env::consts::ARCH.into(),
        format: "a02-docx/text/1".into(),
    }
}

const MAX_FRAME: usize = 1024;

fn send(channel: &mut UnixStream, message: Message) -> io::Result<()> {
    let mut bytes = serde_json::to_vec(&message)?;
    if bytes.len() > MAX_FRAME {
        if !matches!(message, Message::Text { .. }) {
            return Err(io::ErrorKind::InvalidData.into());
        }
        bytes = serde_json::to_vec(&Message::Invalid)?;
    }
    channel.write_all(&(bytes.len() as u32).to_be_bytes())?;
    channel.write_all(&bytes)
}

fn receive(channel: &mut UnixStream) -> io::Result<Message> {
    let mut size = [0; 4];
    channel.read_exact(&mut size)?;
    let len = u32::from_be_bytes(size);
    if len as usize > MAX_FRAME {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut bytes = vec![0; len as usize];
    channel.read_exact(&mut bytes)?;
    Ok(serde_json::from_slice(&bytes)?)
}

struct Sample {
    root: TempDir,
    path: PathBuf,
    bytes: Vec<u8>,
}

impl Sample {
    fn new() -> Self {
        let raw = Command::new("node")
            .current_dir(concat!(env!("CARGO_MANIFEST_DIR"), "/../../tests/preview"))
            .args(["--input-type=module", "-e", "import {buildFixtures} from './formats.mjs'; process.stdout.write(buildFixtures().get('office-doc'))"])
            .output().unwrap();
        assert!(raw.status.success());
        let root = tempfile::Builder::new()
            .prefix("织档. A15 ")
            .tempdir()
            .unwrap();
        let path = root.path().join("Office. 合成 文档.docx");
        fs::write(&path, &raw.stdout).unwrap();
        Self {
            root,
            path,
            bytes: raw.stdout,
        }
    }

    fn open(&self) -> File {
        File::open(&self.path).unwrap()
    }

    fn unchanged(&self) {
        assert_eq!(fs::read(&self.path).unwrap(), self.bytes);
        assert_eq!(fs::read_dir(self.root.path()).unwrap().count(), 1);
    }
}

#[test]
fn reads_one_requested_page_at_a_time() {
    let sample = Sample::new();
    let mut job = Job::start(sample.open()).unwrap();
    assert_ne!(job.pid(), std::process::id());
    assert_eq!(job.page(2).unwrap(), "织档 02");
    assert_eq!(job.page(1).unwrap(), "织档 01");
    drop(job);
    sample.unchanged();
}

#[test]
fn sandbox_blocks_network_and_other_files() {
    let sample = Sample::new();
    let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let mut job = Job::start(sample.open()).unwrap();
    let root = job.root().to_owned();
    std::os::unix::fs::symlink("../neighbor", root.join("task/link")).unwrap();
    job.probe(listener.local_addr().unwrap().port()).unwrap();
    assert!(!root.join("task/extra").exists());
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        io::ErrorKind::WouldBlock
    );
    assert_eq!(fs::read(root.join("task/report")).unwrap(), b"local");
    assert_eq!(fs::read(root.join("neighbor")).unwrap(), b"untouched");
    assert!(!root.join("outside").exists());
    assert_eq!(job.page(1).unwrap(), "织档 01");
    drop(job);
    assert!(!root.exists());
    sample.unchanged();
}

#[test]
fn idle_worker_exits_and_releases_its_directory() {
    let sample = Sample::new();
    let mut job = Job::with_limits(
        sample.open(),
        Limits {
            idle: Duration::from_millis(100),
            ..Limits::default()
        },
    )
    .unwrap();
    let root = job.root().to_owned();
    assert_eq!(job.page(1).unwrap(), "织档 01");
    assert_eq!(job.wait(), Stop::Idle);
    assert!(!root.exists());
    sample.unchanged();
}

#[test]
fn failures_and_cancellation_are_local_to_each_task() {
    let sample = Sample::new();
    let mut peer = Job::start(sample.open()).unwrap();
    for (fault, expected) in [
        (Fault::Crash, Stop::Crashed),
        (Fault::Memory, Stop::Memory),
        (Fault::Hang, Stop::Cancelled),
        (Fault::Hang, Stop::Timeout),
    ] {
        let mut job = Job::with_limits(
            sample.open(),
            Limits {
                time: Duration::from_millis(500),
                ..Limits::default()
            },
        )
        .unwrap();
        let root = job.root().to_owned();
        job.trigger(fault).unwrap();
        if expected == Stop::Cancelled {
            job.cancellation().cancel();
        }
        assert_eq!(peer.page(1).unwrap(), "织档 01");
        assert_eq!(job.wait(), expected);
        assert!(!root.exists());
        assert_eq!(peer.page(2).unwrap(), "织档 02");
    }
    sample.unchanged();
}

#[test]
fn refuses_writable_inputs_before_starting_a_worker() {
    let sample = Sample::new();
    let writable = File::options()
        .read(true)
        .write(true)
        .open(&sample.path)
        .unwrap();
    assert!(matches!(Job::start(writable),Err(e) if e.kind()==io::ErrorKind::PermissionDenied));
    sample.unchanged();
}

#[test]
fn rejects_damaged_and_over_budget_documents() {
    let sample = Sample::new();
    // A02 office-damaged 截取前 64 字节。两种超额对照都保留有效的两页标记。
    let valid = synthetic_archive(0, 0, "织档 01");
    fs::write(&sample.path, valid).unwrap();
    assert_eq!(
        Job::start(sample.open()).unwrap().page(2).unwrap(),
        "织档 02"
    );
    for bytes in [
        sample.bytes[..64].to_vec(),
        synthetic_archive(65536, 0, "织档 01"),
        synthetic_archive(0, 8192, "织档 01"),
    ] {
        fs::write(&sample.path, &bytes).unwrap();
        let mut job = Job::start(sample.open()).unwrap();
        assert_eq!(job.page(1).unwrap_err().kind(), io::ErrorKind::InvalidData);
        assert_eq!(fs::read(&sample.path).unwrap(), bytes);
    }
    fs::write(&sample.path, &sample.bytes).unwrap();
    let mut job = Job::start(sample.open()).unwrap();
    assert!(job.page(0).is_err());
    assert!(job.page(3).is_err());
    assert_eq!(job.page(2).unwrap(), "织档 02");
    sample.unchanged();
}

// 同一正文分别增加未压缩无关部件和高压缩率正文，单独检验输入与解压预算。
fn synthetic_archive(padding: usize, body_padding: usize, first: &str) -> Vec<u8> {
    use std::io::Cursor;
    use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file(
        "padding",
        SimpleFileOptions::default().compression_method(CompressionMethod::Stored),
    )
    .unwrap();
    zip.write_all(&vec![0; padding]).unwrap();
    zip.start_file(
        "word/document.xml",
        SimpleFileOptions::default().compression_method(CompressionMethod::Deflated),
    )
    .unwrap();
    zip.write_all(b"<w:document>").unwrap();
    zip.write_all(&vec![b' '; body_padding]).unwrap();
    zip.write_all(
        format!(r#"<w:t>{first}</w:t><w:br w:type="page"/><w:t>织档 02</w:t></w:document>"#)
            .as_bytes(),
    )
    .unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn another_thread_can_cancel_a_pending_page() {
    let sample = Sample::new();
    let mut peer = Job::start(sample.open()).unwrap();
    let mut job = Job::start(sample.open()).unwrap();
    let root = job.root().to_owned();
    let cancel = job.cancellation();
    let reading = job.observe_pages();
    job.trigger(Fault::HangNextPage).unwrap();
    let pending = std::thread::spawn(move || {
        let result = job.page(2);
        (result, job.wait())
    });
    assert_eq!(reading.recv_timeout(Duration::from_secs(2)).unwrap(), 2);
    assert_eq!(peer.page(1).unwrap(), "织档 01");
    cancel.cancel();
    let (result, reason) = pending.join().unwrap();
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::Interrupted);
    assert_eq!(reason, Stop::Cancelled);
    assert!(!root.exists());
    assert_eq!(peer.page(2).unwrap(), "织档 02");
    sample.unchanged();
}

#[test]
fn oversized_serialized_page_does_not_corrupt_the_next_page() {
    let sample = Sample::new();
    // 原文不足 1 KiB，JSON 转义后超过帧限制。
    let bytes = synthetic_archive(0, 0, &"\"".repeat(800));
    fs::write(&sample.path, &bytes).unwrap();
    let mut job = Job::start(sample.open()).unwrap();
    assert_eq!(job.page(1).unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert_eq!(job.page(2).unwrap(), "织档 02");
    assert_eq!(fs::read(&sample.path).unwrap(), bytes);
}

#[test]
fn malformed_frame_closes_the_job_before_any_reuse() {
    let sample = Sample::new();
    let mut job = Job::start(sample.open()).unwrap();
    let root = job.root().to_owned();
    job.trigger(Fault::BrokenFrame).unwrap();
    assert_eq!(job.page(1).unwrap_err().kind(), io::ErrorKind::InvalidData);
    assert!(!root.exists());
    assert!(job.page(2).is_err());
    assert_eq!(job.wait(), Stop::Protocol);
    sample.unchanged();
}
