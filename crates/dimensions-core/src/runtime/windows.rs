//! LockFileEx byte locks are not inherited. File sharing restrictions, however,
//! survive until the last handle to the open file object closes.
use super::reconnect::{self, Registration};
use std::{
    fs::File,
    io,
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
// Reserve write access to the directory itself, not to its contents. Readers
// share that access; a writer excludes all other reservations. In particular,
// Java can still list, rename and delete saves and open files underneath them.
pub(super) fn world_lock(path: &Path, write: bool) -> io::Result<File> {
    let open = |access, share| {
        File::options()
            .access_mode(access)
            .share_mode(share)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)
    };
    let reserve = |exclusive| {
        let share = FILE_SHARE_READ | FILE_SHARE_DELETE;
        open(
            FILE_READ_ATTRIBUTES | FILE_ADD_FILE,
            if exclusive {
                share
            } else {
                share | FILE_SHARE_WRITE
            },
        )
    };
    let file = reserve(write).map_err(|e| {
        if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) {
            io::Error::new(io::ErrorKind::WouldBlock, "World is already in use")
        } else {
            e
        }
    })?;
    let meta = file.metadata()?;
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err(io::Error::other("Invalid world directory"));
    }
    // Do not assume a filesystem implements directory sharing restrictions.
    match reserve(!write) {
        Err(e) if e.raw_os_error() == Some(ERROR_SHARING_VIOLATION as i32) => (),
        Err(e) => return Err(e),
        Ok(_) => return Err(io::Error::other("Cannot enforce a world lease")),
    }
    let current = open(
        FILE_READ_ATTRIBUTES,
        FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
    )?;
    if file_id(&file).is_none_or(|id| file_id(&current) != Some(id)) {
        return Err(io::Error::other("World directory changed"));
    }
    Ok(file)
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
    attempt: reconnect::Attempt<'_>,
    child: &mut Child,
    worlds: &[File],
) -> io::Result<Registration> {
    let started = stamp(child.as_raw_handle())?;
    transfer(&lease(&root.join(STORAGE))?, child)?;
    let handle = transfer(&lease(&game.join(GAME))?, child)?;
    for world in worlds {
        transfer(world, child)?;
    }
    reconnect::register(root, attempt, child.id(), (started, handle)).map_err(io::Error::other)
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
        let world = game.join("saves/Valley");
        std::fs::create_dir_all(&world).unwrap();
        File::create_new(world.join("level.dat")).unwrap();
        let worlds = super::super::world_lease::for_game(&game).unwrap();
        let attempt = uuid::Uuid::now_v7().to_string();
        let _record = handoff(
            root,
            &game,
            reconnect::Attempt {
                id: &id,
                attempt: &attempt,
                attempted_at: 1,
                demo: true,
                promote: false,
                log: &game.join("launcher.log"),
            },
            &mut child,
            &worlds,
        )
        .unwrap();
        drop((lock, worlds));
        assert!(super::super::world_lease::write(&world).is_err());
        assert!(check_storage(root).is_err());
        assert!(super::super::instance_lock(root, &id).is_err());
        let sessions = reconnect::session_probes(root).unwrap();
        assert_eq!(sessions[0].pid, Some(child.id()));
        assert_eq!(sessions[0].ownership, reconnect::SessionOwnership::Owned);
        child.wait().unwrap();
        assert_eq!(
            reconnect::session_probes(root).unwrap()[0].ownership,
            reconnect::SessionOwnership::Ended
        );
        assert!(check_storage(root).is_ok());
        assert!(super::super::world_lease::write(&world).is_ok());
        assert!(super::super::instance_lock(root, &id).is_ok());
    }
}
