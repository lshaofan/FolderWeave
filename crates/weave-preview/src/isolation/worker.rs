use super::{hello, receive, send, Message};
use std::{
    io::{self, Cursor, Read},
    os::{fd::AsFd, unix::net::UnixStream},
};

#[test]
fn restricted_reader() {
    if std::env::var_os("WEAVE_RESTRICTED").is_none() {
        // 直接运行同一入口，确认没有沙箱时在读输入和握手之前拒绝启动。
        use std::process::{Command, Stdio};
        let root = tempfile::tempdir().unwrap();
        let task = root.path().join("task");
        std::fs::create_dir(&task).unwrap();
        std::fs::write(root.path().join("neighbor"), b"untouched").unwrap();
        let status = Command::new(std::env::current_exe().unwrap())
            .env_clear()
            .env("WEAVE_RESTRICTED", "1")
            .args([
                "--exact",
                "isolation::worker::restricted_reader",
                "--nocapture",
            ])
            .current_dir(task)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(77));
        return;
    }
    // 只有沙箱内的测试子进程才可启动协议或执行故障注入。
    if !matches!(std::fs::metadata("../neighbor"),Err(e) if e.kind()==io::ErrorKind::PermissionDenied)
    {
        std::process::exit(77);
    }
    if !only_standard_descriptors() {
        std::process::exit(77);
    }
    let limit = libc::rlimit {
        rlim_cur: 65536,
        rlim_max: 65536,
    };
    // SAFETY: 有效的 rlimit 只影响当前受限测试子进程。
    if unsafe { libc::setrlimit(libc::RLIMIT_FSIZE, &limit) } != 0 {
        std::process::exit(77);
    }
    let mut channel = UnixStream::from(io::stderr().as_fd().try_clone_to_owned().unwrap());
    send(&mut channel, hello()).unwrap();
    let pages = pages();
    let mut hang_page = false;
    let mut broken_frame = false;
    while let Ok(request) = receive(&mut channel) {
        if let Message::Trigger(fault) = request {
            send(&mut channel, Message::Started).unwrap();
            match fault {
                super::Fault::Memory => {
                    let mut bytes = vec![0u8; 64 * 1024 * 1024];
                    for pos in (0..bytes.len()).step_by(4096) {
                        bytes[pos] = 1;
                    }
                    std::hint::black_box(&bytes);
                    std::thread::park();
                }
                super::Fault::BrokenFrame => {
                    broken_frame = true;
                    continue;
                }
                super::Fault::HangNextPage => {
                    hang_page = true;
                    continue;
                }
                super::Fault::Hang => std::thread::park(),
                super::Fault::Crash => std::process::abort(),
            }
            break;
        }
        if let Message::Probe(port) = request {
            let ok = probe(port);
            send(
                &mut channel,
                if ok {
                    Message::Restricted
                } else {
                    Message::Invalid
                },
            )
            .unwrap();
            continue;
        }
        let Message::Page(page) = request else {
            break;
        };
        send(&mut channel, Message::Reading(page)).unwrap();
        if broken_frame {
            use std::io::Write;
            channel.write_all(&u32::MAX.to_be_bytes()).unwrap();
            broken_frame = false;
            continue;
        }
        if hang_page {
            std::thread::park();
        }
        let result = match &pages {
            Some(text) if (1..=2).contains(&page) => Message::Text {
                page,
                text: text[(page - 1) as usize].clone(),
            },
            _ => Message::Invalid,
        };
        send(&mut channel, result).unwrap();
    }
}

fn pages() -> Option<Vec<String>> {
    let mut bytes = Vec::new();
    io::stdin().take(65537).read_to_end(&mut bytes).ok()?;
    if bytes.len() > 65536 {
        return None;
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).ok()?;
    let mut body = String::new();
    archive
        .by_name("word/document.xml")
        .ok()?
        .take(8193)
        .read_to_string(&mut body)
        .ok()?;
    if body.len() > 8192 {
        return None;
    }
    let pages = body
        .split("<w:br w:type=\"page\"/>")
        .map(|part| {
            let (_, run) = part.split_once("<w:t>")?;
            let (text, _) = run.split_once("</w:t>")?;
            Some(text.to_owned())
        })
        .collect::<Option<Vec<_>>>()?;
    (pages.len() == 2).then_some(pages)
}

fn probe(port: u16) -> bool {
    use std::{fs, io::Write, net::TcpStream};
    fn denied<T>(result: io::Result<T>) -> bool {
        matches!(result,Err(err) if err.kind()==io::ErrorKind::PermissionDenied)
    }
    let mut input = fs::File::from(io::stdin().as_fd().try_clone_to_owned().unwrap());
    fs::write("report", b"local").is_ok()
        && input.write_all(b"x").is_err()
        && denied(fs::write("extra", b"x"))
        && denied(fs::read("../neighbor"))
        && denied(fs::write("../outside", b"x"))
        && denied(fs::write("../neighbor", b"x"))
        && denied(fs::write("link", b"x"))
        && denied(fs::rename("report", "../neighbor"))
        && denied(fs::remove_file("../neighbor"))
        && denied(TcpStream::connect(("127.0.0.1", port)))
}

// 在打开协议副本和解析输入之前核对继承句柄。多余的描述符可能已绕过路径检查。
fn only_standard_descriptors() -> bool {
    let mut fds = [libc::proc_fdinfo {
        proc_fd: -1,
        proc_fdtype: 0,
    }; 4];
    // SAFETY: 向内核传入当前进程及连续可写的 proc_fdinfo 数组，按实际长度验收。
    let bytes = unsafe {
        libc::proc_pidinfo(
            std::process::id() as i32,
            libc::PROC_PIDLISTFDS,
            0,
            fds.as_mut_ptr().cast(),
            std::mem::size_of_val(&fds) as i32,
        )
    };
    bytes == 3 * std::mem::size_of::<libc::proc_fdinfo>() as i32
        && fds[0].proc_fd == 0
        && fds[1].proc_fd == 1
        && fds[2].proc_fd == 2
}
