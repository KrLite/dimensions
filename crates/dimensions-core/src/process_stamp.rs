use std::path::Path;

#[cfg(target_os = "macos")]
pub(crate) fn start(pid: u32) -> Option<u64> {
    if pid == 0 {
        return None;
    }
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = size_of::<libc::proc_bsdinfo>() as libc::c_int;
    // SAFETY: The buffer matches PROC_PIDTBSDINFO and is read only on a full write.
    let info = unsafe {
        if libc::proc_pidinfo(
            pid.try_into().ok()?,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        ) != size
        {
            return None;
        }
        info.assume_init()
    };
    if info.pbi_pid != pid || info.pbi_status == libc::SZOMB {
        return None;
    }
    Some(info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec)
}

#[cfg(target_os = "linux")]
pub(crate) fn start(pid: u32) -> Option<u64> {
    if pid == 0 || pid > i32::MAX as u32 {
        return None;
    }
    let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    stat_start(&stat)
}

#[cfg(target_os = "linux")]
fn stat_start(stat: &[u8]) -> Option<u64> {
    // Field 2 (comm) can contain spaces, closing parentheses and non-UTF-8 bytes.
    let end = stat.iter().rposition(|&byte| byte == b')')?;
    let mut fields = std::str::from_utf8(&stat[end + 1..])
        .ok()?
        .split_ascii_whitespace();
    match fields.next()? {
        "Z" | "X" | "x" => None,
        _ => fields.nth(18)?.parse().ok(), // Field 22, after consuming field 3.
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn owns_log(pid: u32, log: &Path) -> bool {
    if pid == 0 || pid > i32::MAX as u32 {
        return false;
    }
    let Ok(log) = log.metadata() else {
        return false;
    };
    log.is_file()
        && [1, 2]
            .into_iter()
            .all(|fd| matches_log(pid as i32, fd, &log))
}

#[cfg(target_os = "macos")]
fn matches_log(pid: i32, fd: i32, log: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;

    // Darwin's <sys/proc_info.h>: libc exposes vnode_info but not vnode_fdinfo.
    const PROC_PIDFDVNODEINFO: libc::c_int = 1;
    #[repr(C)]
    struct VnodeFdInfo {
        open_flags: u32,
        status: u32,
        offset: libc::off_t,
        file_type: i32,
        guard_flags: u32,
        vnode: libc::vnode_info,
    }

    let mut info = std::mem::MaybeUninit::<VnodeFdInfo>::uninit();
    let size = size_of::<VnodeFdInfo>() as libc::c_int;
    // SAFETY: The buffer matches PROC_PIDFDVNODEINFO and partial results are rejected.
    let stat = unsafe {
        if libc::proc_pidfdinfo(pid, fd, PROC_PIDFDVNODEINFO, info.as_mut_ptr().cast(), size)
            != size
        {
            return false;
        }
        info.assume_init().vnode.vi_stat
    };
    stat.vst_mode & libc::S_IFMT == libc::S_IFREG
        && stat.vst_dev == log.dev() as u32
        && stat.vst_ino == log.ino()
}

#[cfg(target_os = "linux")]
fn matches_log(pid: i32, fd: i32, log: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;

    std::fs::metadata(format!("/proc/{pid}/fd/{fd}"))
        .is_ok_and(|file| file.is_file() && file.dev() == log.dev() && file.ino() == log.ino())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn start(_: u32) -> Option<u64> {
    None
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub(crate) fn owns_log(_: u32, _: &Path) -> bool {
    false
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use tempfile::NamedTempFile;

    #[test]
    fn both_child_streams_must_match_the_regular_file() {
        let log = NamedTempFile::new().unwrap();
        let other = NamedTempFile::new().unwrap();
        for pid in [0, u32::MAX] {
            assert_eq!(start(pid), None);
            assert!(!owns_log(pid, log.path()));
        }
        for stderr in [&log, &other] {
            let mut child = Command::new("/bin/cat")
                .stdin(Stdio::piped())
                .stdout(log.reopen().unwrap())
                .stderr(stderr.reopen().unwrap())
                .spawn()
                .unwrap();
            let pid = child.id();
            let stamp = start(pid).unwrap();
            assert_eq!(owns_log(pid, log.path()), stderr.path() == log.path());
            assert!(!owns_log(pid, other.path()));
            assert_eq!(start(pid), Some(stamp));
            child.wait().unwrap();
            assert!(!owns_log(pid, log.path()));
        }
        assert!(!owns_log(std::process::id(), Path::new("/dev/null")));
    }

    #[test]
    fn unreaped_child_has_no_stamp() {
        let mut child = Command::new("/bin/sh")
            .args(["-c", "exit 0"])
            .spawn()
            .unwrap();
        let pid = child.id();
        let mut info = std::mem::MaybeUninit::<libc::siginfo_t>::uninit();
        // SAFETY: waitid receives writable siginfo storage; WNOWAIT leaves the child a zombie.
        let result = unsafe {
            libc::waitid(
                libc::P_PID,
                pid,
                info.as_mut_ptr(),
                libc::WEXITED | libc::WNOWAIT,
            )
        };
        let stamp = start(pid);
        child.wait().unwrap();
        assert_eq!(result, 0);
        assert_eq!(stamp, None);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn stat_uses_field_22_after_a_non_utf8_comm_with_parentheses() {
        let stat = b"42 (a ) \xff) S 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 20 21 9876543210 23";
        assert_eq!(stat_start(stat), Some(9_876_543_210));
    }
}
