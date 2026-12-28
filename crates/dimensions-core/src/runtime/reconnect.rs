use super::{LiveGame, directory, games_root};
use crate::migration;
#[cfg(unix)]
use crate::process_stamp;
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::{
    fs::{self, File, TryLockError},
    io::{Read, Write},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
struct Record {
    pid: u32,
    started: u64,
    demo: bool,
    device: u64,
    inode: u64,
    #[cfg(windows)]
    lease: usize,
}

pub(super) struct Registration {
    path: PathBuf,
    identity: (u64, u64),
    // Keep the file ID from being recycled if another registration replaces it.
    _file: File,
}

impl Drop for Registration {
    fn drop(&mut self) {
        // The instance lock serializes this check and unlink with publication.
        if file_id(&self.path) == Some(self.identity) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(unix)]
fn file_id(path: &Path) -> Option<(u64, u64)> {
    let meta = path.symlink_metadata().ok()?;
    meta.is_file().then(|| (meta.dev(), meta.ino()))
}
#[cfg(windows)]
use super::windows::log_id as file_id;

pub(super) fn register(
    root: &Path,
    id: &str,
    pid: u32,
    demo: bool,
    #[cfg(windows)] identity: (u64, usize),
) -> Option<Registration> {
    let dir = directory(root, "sessions").ok()?;
    let path = dir.join(format!("{id}.json"));
    let (device, inode) = file_id(&games_root(root).ok()?.join(id).join("launcher.log"))?;
    let record = Record {
        pid,
        #[cfg(unix)]
        started: process_stamp::start(pid)?,
        #[cfg(windows)]
        started: identity.0,
        #[cfg(windows)]
        lease: identity.1,
        demo,
        device,
        inode,
    };
    let mut file = tempfile::NamedTempFile::new_in(dir).ok()?;
    file.write_all(&serde_json::to_vec(&record).ok()?).ok()?;
    let identity = file_id(file.path())?;
    let file = file.persist(&path).ok()?;
    Some(Registration {
        path,
        identity,
        _file: file,
    })
}

fn open(path: &Path) -> Option<File> {
    let mut options = File::options();
    #[cfg(unix)]
    options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(
        &mut options,
        windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
    );
    options.read(true).open(path).ok()
}

fn read(path: &Path) -> Option<Record> {
    let file = open(path)?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > 1024 {
        return None;
    }
    serde_json::from_reader(file.take(1024)).ok()
}

fn inspect(root: &Path, game: &Path, id: &str, path: &Path) -> Option<LiveGame> {
    if !game.symlink_metadata().ok()?.is_dir() {
        return None;
    }
    let lock = open(&game.join("runtime.lock"))?;
    if !lock.metadata().ok()?.is_file() {
        return None;
    }
    let ended = match lock.try_lock() {
        Ok(()) => true,
        Err(TryLockError::WouldBlock) => false,
        Err(_) => return None,
    };
    #[cfg(windows)]
    let ended = ended && !super::windows::busy(game).ok()?;
    let record = read(path);
    if ended {
        let _ = fs::remove_file(path);
    }
    let record = record?;
    let log = game.join("launcher.log");
    if file_id(&log)? != (record.device, record.inode) {
        return None;
    }
    if ended {
        if !record.demo
            && let Ok(text) = super::read_tail(game)
            && text.contains("[Render thread/INFO]: Stopping!")
            && !text.contains("---- Minecraft Crash Report ----")
            && !text.contains("#@!@# Game crashed!")
            && !text.contains("Encountered an unexpected exception")
            && super::startup_log(game)
                .is_ok_and(|bytes| super::rendered(&String::from_utf8_lossy(&bytes)))
            && let Ok(row) = super::instance(root, id)
            && let Ok(None) = migration::development(root, &row)
        {
            let _ = super::record_played(root, id, false);
        }
        return None;
    }
    #[cfg(windows)]
    if !super::windows::owns(game, record.pid, record.started, record.lease) {
        return None;
    }
    #[cfg(unix)]
    if !process_stamp::owns_log(record.pid, &log)
        || process_stamp::start(record.pid) != Some(record.started)
    {
        return None;
    }
    Some(LiveGame {
        id: id.to_owned(),
        pid: record.pid,
        started: record.started as i64,
        demo: record.demo,
    })
}

// A JVM may close stdout before releasing its inherited instance lock. The
// registration is removed by inspect only once that lock is available.
pub fn awaiting_exit(root: &Path, id: &str) -> bool {
    uuid::Uuid::try_parse(id).is_ok() && root.join("sessions").join(format!("{id}.json")).exists()
}

pub fn sessions(root: &Path) -> Result<Vec<LiveGame>, String> {
    let dir = root.join("sessions");
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Ok(Vec::new());
    }
    let games = games_root(root)?;
    let mut result = Vec::new();
    for entry in fs::read_dir(dir).map_err(super::message)? {
        let path = entry.map_err(super::message)?.path();
        let Some(id) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".json"))
        else {
            continue;
        };
        if id.len() == 36
            && uuid::Uuid::try_parse(id).is_ok()
            && let Some(game) = inspect(root, &games.join(id), id, &path)
        {
            result.push(game);
        }
    }
    Ok(result)
}

#[cfg(all(unix, test))]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};

    fn launch(root: &Path, game: &Path, lock: &File) -> Child {
        let log = tempfile::NamedTempFile::new_in(game)
            .unwrap()
            .persist(game.join("launcher.log"))
            .unwrap();
        let mut cmd = Command::new("/bin/cat");
        cmd.stdin(Stdio::piped())
            .stdout(log.try_clone().unwrap())
            .stderr(log);
        super::super::spawn_locked(&mut cmd, root, lock).unwrap()
    }

    #[test]
    fn normal_exit_retires_before_reconnect_and_immediate_relaunch() {
        if !super::super::in_lock_test_child() {
            return;
        }
        use super::super::{Session, game_dir, instance, instance_lock, quick_play};
        use crate::library::{self, Loader, PlayedTarget};

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let id = library::create(
            &root.join("instances"),
            "Game".into(),
            "1.20.1".into(),
            Loader::Vanilla,
        )
        .unwrap()
        .id;
        let game = game_dir(root, &id).unwrap();
        let lock = instance_lock(root, &id).unwrap();
        let mut child = launch(root, &game, &lock);
        let stale = register(root, &id, child.id(), false).unwrap();
        let session = Session {
            _registration: Some(register(root, &id, child.id(), false).unwrap()),
            _instance: lock,
        };
        assert_eq!(sessions(root).unwrap()[0].pid, child.id());
        let clean_exit = concat!(
            "[Render thread/INFO]: Created: minecraft:textures/atlas/gui.png-atlas\n",
            "[Render thread/INFO]: Stopping!\n"
        );
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(clean_exit.as_bytes()).unwrap();
        assert!(child.wait().unwrap().success());
        assert!(sessions(root).unwrap().is_empty());
        assert!(awaiting_exit(root, &id));
        assert!(instance_lock(root, &id).is_err());
        assert_eq!(instance(root, &id).unwrap().last_played, 0);

        let target = || PlayedTarget::Server {
            id: "server".into(),
            address: "localhost".into(),
        };
        quick_play::settle(root, &id, Some(target()), session).unwrap();
        assert!(!awaiting_exit(root, &id));
        assert!(sessions(root).unwrap().is_empty());
        assert_eq!(instance(root, &id).unwrap().last_target, Some(target()));

        let lock = instance_lock(root, &id).unwrap();
        let mut child = launch(root, &game, &lock);
        let next = register(root, &id, child.id(), false).unwrap();
        drop(stale);
        assert_eq!(sessions(root).unwrap()[0].pid, child.id());
        assert!(child.wait().unwrap().success());
        drop(next);
        assert!(!awaiting_exit(root, &id));
    }

    #[test]
    fn detached_child_requires_unchanged_identity_log_and_lock() {
        if !super::super::in_lock_test_child() {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let id = uuid::Uuid::now_v7().to_string();
        let game = super::super::game_dir(root, &id).unwrap();
        let lock = super::super::lock(&game).unwrap();
        let log = game.join("launcher.log");
        let mut child = launch(root, &game, &lock);
        let registration = register(root, &id, child.id(), true).unwrap();
        drop(lock);
        let path = registration.path.clone();
        let original = fs::read(&path).unwrap();
        let mut changed = read(&path).unwrap();
        changed.started += 1;
        fs::write(&path, serde_json::to_vec(&changed).unwrap()).unwrap();
        assert!(sessions(root).unwrap().is_empty());
        fs::write(&path, b"invalid").unwrap();
        assert!(sessions(root).unwrap().is_empty());
        fs::write(&path, original).unwrap();
        let found = sessions(root).unwrap();
        assert_eq!(found[0].pid, child.id());
        assert!(found[0].demo);
        fs::rename(&log, game.join("old")).unwrap();
        fs::write(&log, b"other").unwrap();
        assert!(sessions(root).unwrap().is_empty());
        assert!(awaiting_exit(root, &id));
        child.wait().unwrap();
        assert!(sessions(root).unwrap().is_empty());
        assert!(!awaiting_exit(root, &id));
    }
}
