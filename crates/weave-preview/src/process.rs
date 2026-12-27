pub(crate) fn resident_bytes(pid: u32) -> Option<u64> {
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
pub(crate) fn only_standard_descriptors() -> bool {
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
