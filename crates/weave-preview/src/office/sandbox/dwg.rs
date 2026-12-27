//! 仅使用已核验版本的本地转换器。它只能写入本次创建的空白临时件。
//! 输出仍按外部 DXF 处理，再由另一隔离进程解析。
use super::{io, launch, CString, UnixStream};
use crate::process::resident_bytes;
use std::{
    fs::{File, OpenOptions},
    io::{ErrorKind, Read, Seek, Write},
    os::unix::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    },
    path::Path,
    time::{Duration, Instant},
};
const EXE: &str = "/opt/homebrew/Cellar/libredwg/0.14/bin/dwg2dxf";
const LIB: &str = "/opt/homebrew/Cellar/libredwg/0.14/lib/libredwg.0.dylib";
const PROFILE: &str = r#"(version 1)(deny default)
(allow process-exec (literal (param "BIN")))
(allow file-read* file-map-executable (literal (param "BIN")) (literal (param "LIB")) (subpath "/System/Library") (subpath "/usr/lib"))
(allow file-read* (literal "/dev/fd/0") (literal (param "OUT")))
(allow file-write-data (literal (param "OUT")))
(allow sysctl-read)(allow file-read-data (literal "/"))"#;
const CAP: u64 = 10 * 1024 * 1024;
struct Component {
    path: &'static str,
    file: File,
    before: std::fs::Metadata,
}
impl Component {
    fn verify(&self) -> io::Result<()> {
        let now = self.file.metadata()?;
        let path = Path::new(self.path);
        let at_path = path.symlink_metadata()?;
        if !now.is_file()
            || now.mode() & 0o022 != 0
            || path.canonicalize()? != path
            || now.dev() != at_path.dev()
            || now.ino() != at_path.ino()
            || now.ctime() != self.before.ctime()
            || now.ctime_nsec() != self.before.ctime_nsec()
            || now.len() != self.before.len()
        {
            return Err(ErrorKind::NotFound.into());
        }
        Ok(())
    }
    fn read(path: &'static str, len: u64, digest: &str) -> io::Result<Self> {
        let file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)?;
        let before = file.metadata()?;
        if !before.is_file() || before.len() != len {
            return Err(ErrorKind::NotFound.into());
        }
        let mut bytes = Vec::with_capacity(len as usize);
        (&file).take(len + 1).read_to_end(&mut bytes)?;
        unsafe extern "C" {
            fn CC_SHA256(bytes: *const u8, len: u32, result: *mut u8) -> *mut u8;
        }
        let mut result = [0u8; 32];
        // SAFETY: 系统 CommonCrypto 仅同步读取上述有界字节，写入 32 字节摘要。
        unsafe {
            CC_SHA256(bytes.as_ptr(), bytes.len() as u32, result.as_mut_ptr());
        }
        if bytes.len() as u64 != len
            || digest.len() != 64
            || !result
                .iter()
                .zip(digest.as_bytes().as_chunks::<2>().0)
                .all(|(a, b)| format!("{a:02x}").as_bytes() == b)
        {
            return Err(ErrorKind::NotFound.into());
        }
        let component = Self { file, path, before };
        component.verify()?;
        Ok(component)
    }
}
pub(crate) fn convert(bytes: &[u8], active: &impl Fn() -> bool) -> io::Result<Vec<u8>> {
    if bytes.len() as u64 > CAP {
        return Err(ErrorKind::OutOfMemory.into());
    }
    if !bytes.starts_with(b"AC")
        || bytes
            .get(2..6)
            .is_none_or(|v| !v.iter().all(u8::is_ascii_digit))
    {
        return Err(ErrorKind::InvalidData.into());
    }
    if Path::new("/opt/homebrew/bin/dwg2dxf").canonicalize()? != Path::new(EXE) {
        return Err(ErrorKind::NotFound.into());
    }
    let bin = Component::read(
        EXE,
        51872,
        "dfec5fec85beb466d758ade65a3cdf66e0cdf07e7c525dd036da015d53503638",
    )?;
    let lib = Component::read(
        LIB,
        19787920,
        "3d6e26512ddc2ab3c916f225ba64149af9e9ffce25e553b65a3cfda2abb645ae",
    )?;
    let mut input = tempfile::tempfile()?;
    input.write_all(bytes)?;
    input.rewind()?;
    let dir = tempfile::Builder::new()
        .permissions(std::fs::Permissions::from_mode(0o700))
        .tempdir()?;
    let mut output = tempfile::NamedTempFile::new_in(dir.path())?;
    let path = output.path().canonicalize()?;
    let raw = path.as_os_str().as_bytes();
    let args = vec![
        c"/usr/bin/sandbox-exec".to_owned(),
        c"-D".to_owned(),
        CString::new(format!("BIN={EXE}"))?,
        c"-D".to_owned(),
        CString::new(format!("LIB={LIB}"))?,
        c"-D".to_owned(),
        CString::new([b"OUT=", raw].concat())?,
        c"-p".to_owned(),
        CString::new(PROFILE)?,
        CString::new(EXE)?,
        c"-y".to_owned(),
        c"-o".to_owned(),
        CString::new(raw)?,
        c"/dev/fd/0".to_owned(),
    ];
    let (mut drain, pipe) = UnixStream::pair()?;
    drain.set_read_timeout(Some(Duration::from_millis(35)))?;
    bin.verify()?;
    lib.verify()?;
    if !active() {
        return Err(ErrorKind::Interrupted.into());
    }
    let mut job = launch(args, pipe, Some(&input))?;
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if !active() {
            return Err(ErrorKind::Interrupted.into());
        }
        if Instant::now() > deadline {
            return Err(ErrorKind::TimedOut.into());
        }
        let mut status = 0;
        // SAFETY: 只回收本次转换器。正常退出后清除句柄，避免 Drop 再操作已回收的进程。
        let rc = unsafe { libc::waitpid(job.0, &mut status, libc::WNOHANG) };
        if rc > 0 {
            job.0 = 0;
            if status == 0 {
                break;
            }
            return Err(
                if libc::WIFEXITED(status) && libc::WEXITSTATUS(status) == 71 {
                    ErrorKind::Unsupported
                } else {
                    ErrorKind::InvalidData
                }
                .into(),
            );
        }
        if rc < 0 {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(libc::ECHILD) {
                job.0 = 0;
            }
            if e.kind() != ErrorKind::Interrupted {
                return Err(e);
            }
        }
        if resident_bytes(job.id()).is_some_and(|n| n > 256 * 1024 * 1024)
            || output.as_file().metadata()?.len() > CAP
        {
            return Err(ErrorKind::OutOfMemory.into());
        }
        if let Err(e) = drain.read(&mut [0; 4096]) {
            if !matches!(
                e.kind(),
                ErrorKind::Interrupted | ErrorKind::TimedOut | ErrorKind::WouldBlock
            ) {
                return Err(e);
            }
        }
    }
    if !active() {
        return Err(ErrorKind::Interrupted.into());
    }
    bin.verify()?;
    lib.verify()?;
    let meta = output.as_file().metadata()?;
    let at = path.symlink_metadata()?;
    if meta.dev() != at.dev() || meta.ino() != at.ino() || meta.nlink() != 1 || meta.len() == 0 {
        return Err(ErrorKind::InvalidData.into());
    }
    if meta.len() > CAP {
        return Err(ErrorKind::OutOfMemory.into());
    }
    let mut data = vec![0; meta.len() as usize];
    output.rewind()?;
    output.read_exact(&mut data)?;
    Ok(data)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unknown_converter_and_malformed_signatures_are_not_executed() {
        assert_eq!(
            convert(b"not a drawing", &|| true).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        assert!(
            matches!(Component::read("/bin/true",51872,&"0".repeat(64)),Err(e) if e.kind()==ErrorKind::NotFound)
        );
    }
}
