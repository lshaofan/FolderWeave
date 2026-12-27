//! 只在新进程上设置 CLOEXEC_DEFAULT，不改 Tauri 其他线程的句柄状态。
use super::{io, UnixStream, PROFILE};
use std::{
    ffi::CString,
    os::{fd::AsRawFd, unix::ffi::OsStrExt},
    ptr,
};
#[path = "dwg.rs"]
pub(super) mod dwg;
pub(super) struct Job(libc::pid_t);
impl Job {
    pub(super) fn id(&self) -> u32 {
        self.0 as u32
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        if self.0 <= 0 {
            return;
        }
        // SAFETY: pid 是本次启动的独占子进程，未通过 waitpid 回收前不会复用。
        unsafe {
            libc::kill(self.0, libc::SIGKILL);
            while libc::waitpid(self.0, ptr::null_mut(), 0) == -1
                && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted
            {}
        }
    }
}
fn check(rc: libc::c_int) -> io::Result<()> {
    if rc == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(rc))
    }
}
pub(super) fn start(pipe: UnixStream, test: bool) -> io::Result<Job> {
    let exe = std::env::current_exe()?.canonicalize()?;
    let exe = exe.as_os_str().as_bytes();
    let path = c"/usr/bin/sandbox-exec";
    let mut args = vec![
        path.to_owned(),
        c"-D".to_owned(),
        CString::new([b"EXE=", exe].concat())?,
        c"-p".to_owned(),
        CString::new(PROFILE)?,
        CString::new(exe)?,
    ];
    if test {
        args.extend([
            c"--exact".to_owned(),
            c"office_worker_entry".to_owned(),
            c"--nocapture".to_owned(),
        ]);
    } else {
        args.push(c"--offline-preview-worker".to_owned());
    }
    launch(args, pipe, None)
}
fn launch(args: Vec<CString>, pipe: UnixStream, input: Option<&std::fs::File>) -> io::Result<Job> {
    let path = c"/usr/bin/sandbox-exec";
    let mut argv: Vec<_> = args.iter().map(|s| s.as_ptr().cast_mut()).collect();
    argv.push(ptr::null_mut());
    let envp = [
        if input.is_none() {
            c"FW_OFFICE_CHILD=1".as_ptr().cast_mut()
        } else {
            ptr::null_mut()
        },
        ptr::null_mut(),
    ];
    let null = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open("/dev/null")?;
    let mut attr = ptr::null_mut();
    let mut actions = ptr::null_mut();
    // SAFETY: 字符串、参数和描述符在同步 spawn 调用期间存活。仅销毁已初始化对象。
    unsafe {
        check(libc::posix_spawnattr_init(&mut attr))?;
        if let Err(err) = check(libc::posix_spawn_file_actions_init(&mut actions)) {
            libc::posix_spawnattr_destroy(&mut attr);
            return Err(err);
        }
        let result = (|| {
            check(libc::posix_spawnattr_setflags(
                &mut attr,
                libc::POSIX_SPAWN_CLOEXEC_DEFAULT as _,
            ))?;
            check(libc::posix_spawn_file_actions_addchdir_np(
                &mut actions,
                c"/".as_ptr(),
            ))?;
            for (fd, to) in [
                (input.map(AsRawFd::as_raw_fd).unwrap_or(null.as_raw_fd()), 0),
                (null.as_raw_fd(), 1),
                (pipe.as_raw_fd(), 2),
            ] {
                check(libc::posix_spawn_file_actions_adddup2(&mut actions, fd, to))?;
            }
            let mut pid = 0;
            check(libc::posix_spawn(
                &mut pid,
                path.as_ptr(),
                &actions,
                &attr,
                argv.as_ptr(),
                envp.as_ptr(),
            ))?;
            Ok(Job(pid))
        })();
        libc::posix_spawn_file_actions_destroy(&mut actions);
        libc::posix_spawnattr_destroy(&mut attr);
        result
    }
}
