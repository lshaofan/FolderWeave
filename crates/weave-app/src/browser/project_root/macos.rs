use super::Dir;
use std::{mem::MaybeUninit, os::fd::AsRawFd};

// 文件系统分配的设备号会随挂载变化。用系统返回的本地挂载点查询卷 UUID，
// 不列目录、不用用户输入的路径探测其他卷。
fn volume_uuid(mount: &libc::statfs) -> Option<[u8; 16]> {
    let mut attrs = libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: 0,
        volattr: libc::ATTR_VOL_INFO | libc::ATTR_VOL_UUID,
        dirattr: 0,
        fileattr: 0,
        forkattr: 0,
    };
    #[repr(C)]
    struct ResultBuffer {
        size: u32,
        uuid: [u8; 16],
    }
    let mut result = ResultBuffer {
        size: 0,
        uuid: [0; 16],
    };
    let size = size_of::<ResultBuffer>();
    // SAFETY: 验证挂载名终止符，返回缓冲按 getattrlist 的长度头和 16 字节 UUID 排列。
    let success = mount.f_mntonname.contains(&0)
        && unsafe {
            libc::getattrlist(
                mount.f_mntonname.as_ptr(),
                (&raw mut attrs).cast(),
                (&raw mut result).cast(),
                size,
                libc::FSOPT_NOFOLLOW,
            )
        } == 0;
    (success && result.size as usize == size && result.uuid != [0; 16]).then_some(result.uuid)
}

pub(super) fn volume(dir: &Dir) -> Option<(Vec<u8>, bool)> {
    probe_volume(dir, false)
}

// 联系人另存额外验证过 HFS+ 的排他创建和满盘恢复，不能据此开放项目首存。
pub(super) fn contact_volume(dir: &Dir) -> Option<(Vec<u8>, bool)> {
    probe_volume(dir, true)
}

fn probe_volume(dir: &Dir, allow_hfs: bool) -> Option<(Vec<u8>, bool)> {
    let fd = dir.as_raw_fd();
    let mut mount = MaybeUninit::uninit();
    let mut stat = MaybeUninit::uninit();
    // SAFETY: fd 在调用期间由 dir 持有。两个输出均仅在系统调用成功后读取。
    let (mount, stat) = unsafe {
        if libc::fstatfs(fd, mount.as_mut_ptr()) != 0 || libc::fstat(fd, stat.as_mut_ptr()) != 0 {
            return None;
        }
        (mount.assume_init(), stat.assume_init())
    };
    #[cfg(test)]
    let mount = tests::mount_override(mount);
    if mount.f_flags & libc::MNT_LOCAL as u32 == 0 {
        return None;
    }
    let uuid = volume_uuid(&mount)?;
    let fs = mount.f_fstypename.map(|c| c as u8);
    let supported = fs.starts_with(b"apfs\0") || (allow_hfs && fs.starts_with(b"hfs\0"));
    let writable = supported && mount.f_flags & libc::MNT_RDONLY as u32 == 0
        && stat.st_flags & (libc::UF_IMMUTABLE | libc::SF_IMMUTABLE) == 0
        // SAFETY: 对已授权目录自身检查当前有效身份的写入和搜索权限，不创建试写文件。
        && unsafe { libc::faccessat(fd, c".".as_ptr(), libc::W_OK | libc::X_OK, libc::AT_EACCESS) } == 0;
    Some((uuid.to_vec(), writable))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browser::ContactOutput;
    use tempfile::tempdir;

    thread_local! {
        static MOUNT:std::cell::Cell<Option<(&'static [u8],u32)>>=const{std::cell::Cell::new(None)};
    }
    pub(super) fn mount_override(mut mount: libc::statfs) -> libc::statfs {
        if let Some((name, flags)) = MOUNT.get() {
            mount.f_fstypename.fill(0);
            for (dest, b) in mount.f_fstypename.iter_mut().zip(name) {
                *dest = *b as _;
            }
            mount.f_flags = flags;
        }
        mount
    }

    #[test]
    fn contact_export_rechecks_local_verified_media_and_rejects_readonly_mounts() {
        let home = tempdir().unwrap();
        let out = tempdir().unwrap();
        let dest = out.path().join("private.csv");
        let local = libc::MNT_LOCAL as u32;
        let select = || ContactOutput::select(&dest, home.path());
        for (name, flags) in [
            (b"exfat".as_slice(), local),
            (b"apfs", local | libc::MNT_RDONLY as u32),
            (b"hfs", local | libc::MNT_RDONLY as u32),
            (b"apfs", 0),
        ] {
            let selected = select().unwrap();
            MOUNT.set(Some((name, flags)));
            assert!(select().is_err());
            assert!(selected.save(b"private").is_err());
            MOUNT.set(None);
            assert!(!dest.exists());
            assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
        }
        MOUNT.set(Some((b"hfs", local)));
        assert!(select().is_ok());
        let dir = Dir::open_ambient_dir(out.path(), cap_std::ambient_authority()).unwrap();
        assert!(!volume(&dir).unwrap().1);
        MOUNT.set(None);
    }
}
