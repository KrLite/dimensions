//! LockFileEx byte locks are not inherited. File sharing restrictions, however,
//! survive until the last handle to the open file object closes.
use super::reconnect::{self, Registration};
use std::{
    fs::File,
    io::{self, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
    },
    path::Path,
    process::Child,
    ptr,
};
use windows_sys::Win32::{Foundation::*, Storage::FileSystem::*, System::Threading::*};

const GAME: &str = ".dimensions-game.lease";
const STORAGE: &str = "storage.lease";

fn lease(path: &Path) -> io::Result<File> {
    if !path.try_exists()? {
        match File::create_new(path) {
            Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
            _ => (),
        }
    }
    let file = File::options()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("Invalid game lease"));
    }
    Ok(file)
}
fn occupied(path: &Path) -> io::Result<bool> {
    match File::options()
        .read(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
    {
        Ok(_) => Ok(false),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => Ok(true),
        Err(e) => Err(e),
    }
}
pub(super) fn busy(game: &Path) -> io::Result<bool> {
    occupied(&game.join(GAME))
}
pub fn check_storage(root: &Path) -> Result<(), String> {
    if occupied(&root.join(STORAGE)).map_err(super::message)? {
        return Err("Quit running games before moving game files".into());
    }
    Ok(())
}
fn file_id(file: &File) -> Option<(u64, u64)> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file stays open throughout the synchronous metadata query.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return None;
    }
    Some((
        info.dwVolumeSerialNumber as u64,
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}
pub(super) fn log_id(path: &Path) -> Option<(u64, u64)> {
    let file = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)
        .ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    file_id(&file)
}
fn stamp(process: HANDLE) -> io::Result<u64> {
    let [mut creation, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: process is held by the caller; all output pointers are distinct.
    if unsafe { GetProcessTimes(process, &mut creation, &mut exit, &mut kernel, &mut user) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((u64::from(creation.dwHighDateTime) << 32) | u64::from(creation.dwLowDateTime))
}
fn transfer(file: &File, child: &Child) -> io::Result<usize> {
    let mut remote = ptr::null_mut();
    // SAFETY: both source handles are borrowed for this call. The child owns
    // the new non-inheritable handle until Windows tears down the process.
    if unsafe {
        DuplicateHandle(
            GetCurrentProcess(),
            file.as_raw_handle(),
            child.as_raw_handle(),
            &mut remote,
            0,
            0,
            DUPLICATE_SAME_ACCESS,
        )
    } == 0
    {
        return Err(io::Error::last_os_error());
    }
    Ok(remote as usize)
}
pub(super) fn handoff(
    root: &Path,
    game: &Path,
    id: &str,
    child: &mut Child,
    demo: bool,
) -> io::Result<Registration> {
    let started = stamp(child.as_raw_handle())?;
    transfer(&lease(&root.join(STORAGE))?, child)?;
    let handle = transfer(&lease(&game.join(GAME))?, child)?;
    let record = reconnect::register(root, id, child.id(), demo, (started, handle))
        .ok_or_else(|| io::Error::other("Could not register game"))?;
    child
        .stdin
        .as_mut()
        .ok_or_else(|| io::Error::other("No game input"))?
        .write_all(&[1])?;
    Ok(record)
}
pub(super) fn owns(game: &Path, pid: u32, started: u64, lease: usize) -> bool {
    if pid == 0 || lease == 0 || lease > isize::MAX as usize {
        return false;
    }
    let mut local = ptr::null_mut();
    // SAFETY: validate the process creation timestamp before checking the exact
    // lease handle we transferred. Request metadata access only, never file data.
    unsafe {
        let raw = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_DUP_HANDLE | PROCESS_SYNCHRONIZE,
            0,
            pid,
        );
        if raw.is_null() {
            return false;
        }
        let process = OwnedHandle::from_raw_handle(raw);
        if stamp(raw).ok() != Some(started)
            || DuplicateHandle(
                raw,
                lease as HANDLE,
                GetCurrentProcess(),
                &mut local,
                FILE_READ_ATTRIBUTES,
                0,
                0,
            ) == 0
        {
            return false;
        }
        let file = File::from_raw_handle(local);
        let Some(identity) = file_id(&file) else {
            return false;
        };
        log_id(&game.join(GAME)) == Some(identity)
            && WaitForSingleObject(process.as_raw_handle(), 0) == WAIT_TIMEOUT
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    #[test]
    fn detached_child_retains_both_leases_until_exit() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let id = crate::library::create(
            &root.join("instances"),
            "Demo".into(),
            "26.3".into(),
            crate::library::Loader::Vanilla,
        )
        .unwrap()
        .id;
        let game = super::super::game_dir(root, &id).unwrap();
        let lock = super::super::instance_lock(root, &id).unwrap();
        let log = File::create(game.join("launcher.log")).unwrap();
        let mut child = Command::new("cmd.exe")
            .args(["/D", "/C", "set /p ready="])
            .stdin(Stdio::piped())
            .stdout(log)
            .spawn()
            .unwrap();
        let _record = handoff(root, &game, &id, &mut child, true).unwrap();
        drop(lock);
        assert!(check_storage(root).is_err());
        assert!(super::super::instance_lock(root, &id).is_err());
        let sessions = reconnect::sessions(root).unwrap();
        assert_eq!(sessions[0].pid, child.id());
        child.wait().unwrap();
        assert!(reconnect::sessions(root).unwrap().is_empty());
        assert!(check_storage(root).is_ok());
        assert!(super::super::instance_lock(root, &id).is_ok());
    }
}
