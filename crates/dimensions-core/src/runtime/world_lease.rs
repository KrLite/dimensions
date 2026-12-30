//! Reserve the directory object, not an instance, a pathname, or level.dat
//! (which Minecraft replaces). Nothing is created in the save or its parent.
use crate::{preferences::checked_metadata, worlds};
#[cfg(any(test, unix))]
use std::fs;
use std::{
    fs::File,
    io::{self, ErrorKind},
    path::Path,
};

#[cfg(unix)]
fn world_lock(path: &Path, write: bool) -> io::Result<File> {
    use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW)
        .open(path)?;
    let result = if write {
        file.try_lock()
    } else {
        file.try_lock_shared()
    };
    result.map_err(|e| match e {
        fs::TryLockError::WouldBlock => {
            io::Error::new(ErrorKind::WouldBlock, "World is already in use")
        }
        fs::TryLockError::Error(e) => e,
    })?;
    let held = file.metadata()?;
    let current = worlds::metadata(path)?;
    if (held.dev(), held.ino()) != (current.dev(), current.ino()) {
        return Err(io::Error::other("World directory changed"));
    }
    Ok(file)
}

#[cfg(windows)]
use super::windows::world_lock;

#[cfg(not(any(unix, windows)))]
fn world_lock(_: &Path, _: bool) -> io::Result<File> {
    Err(io::Error::other("Cannot enforce a world lease"))
}

fn acquire(path: &Path, write: bool) -> io::Result<File> {
    if !checked_metadata(path)?.is_dir() {
        return Err(io::Error::other("Not a world directory"));
    }
    world_lock(path, write)
}

/// Hold through copy/verification, before taking the native session lock.
/// A directory lease excludes Dimensions writers, not external games.
pub(crate) fn read(world: &Path) -> io::Result<File> {
    acquire(world, false)
}

/// Hold through mutation/deletion, before taking the native session lock.
pub(crate) fn write(world: &Path) -> io::Result<File> {
    acquire(world, true)
}

fn marker(path: &Path) -> io::Result<bool> {
    match worlds::metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
        Ok(meta) if meta.is_file() => {
            // On Windows the link count is only available from a handle.
            #[cfg(windows)]
            drop(worlds::open_file(path, false)?);
            Ok(true)
        }
        Ok(_) => Err(io::Error::other(format!(
            "Invalid world file: {}",
            path.display()
        ))),
    }
}

pub(super) fn reserve(path: &Path) -> io::Result<Option<File>> {
    if !worlds::metadata(path)?.is_dir() {
        return Ok(None);
    }
    // Damaged saves and recovery-only entries can still be opened from the
    // menu. Do not depend on a cached index, a displayable name or valid NBT.
    let level = marker(&path.join("level.dat"))?;
    let recovery = marker(&path.join("level.dat_old"))?;
    let session = path.join("session.lock");
    if !level && !recovery && !marker(&session)? {
        return Ok(None);
    }
    let lease = write(path)?;
    // A stale file is normal. Probe Java's native lock but leave it available
    // to the JVM, and never create or truncate it on behalf of Minecraft.
    drop(worlds::lock_session(&session)?);
    Ok(Some(lease))
}

#[cfg(test)]
pub(super) fn for_game(game: &Path) -> io::Result<Vec<File>> {
    if !checked_metadata(game)?.is_dir() {
        return Err(io::Error::other("Invalid game directory"));
    }
    let saves = game.join("saves");
    match worlds::metadata(&saves) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e),
        Ok(meta) if !meta.is_dir() => return Err(io::Error::other("Invalid saves directory")),
        Ok(_) => (),
    }
    let mut leases = Vec::new();
    for entry in fs::read_dir(&saves)? {
        let path = entry?.path();
        match reserve(&path) {
            Ok(Some(lease)) => leases.push(lease),
            Ok(None) => (),
            Err(e) => return Err(io::Error::new(e.kind(), format!("{}: {e}", path.display()))),
        }
    }
    Ok(leases)
}

#[cfg(unix)]
pub(super) fn spawn(
    mut cmd: std::process::Command,
    root: &Path,
    instance: &File,
    leases: &[File],
) -> io::Result<std::process::Child> {
    use std::os::fd::AsRawFd;
    if !leases.is_empty() {
        super::inherit_locks(
            &mut cmd,
            leases.iter().map(AsRawFd::as_raw_fd).collect::<Vec<_>>(),
        );
    }
    super::spawn_locked(&mut cmd, root, instance)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{path::PathBuf, process::Command};

    fn save(game: &Path, name: &str) -> PathBuf {
        let world = game.join("saves").join(name);
        fs::create_dir_all(&world).unwrap();
        fs::write(world.join("level.dat"), b"damaged NBT").unwrap();
        world
    }

    #[test]
    fn readers_share_but_exclude_launch_and_delete_through_aliases() {
        #[cfg(unix)]
        if !super::super::in_lock_test_child() {
            return;
        }
        let game = tempfile::tempdir().unwrap();
        let world = save(game.path(), "Valley");
        let alias = game.path().join("saves/./Valley");
        let first = read(&world).unwrap();
        let second = read(&alias).unwrap();
        assert_eq!(
            for_game(game.path()).unwrap_err().kind(),
            ErrorKind::WouldBlock
        );
        drop(first);
        assert_eq!(write(&world).unwrap_err().kind(), ErrorKind::WouldBlock);
        drop(second);
        let writer = write(&alias).unwrap();
        assert!(read(&world).is_err());
        assert!(write(&world).is_err());
        drop(writer);
        assert!(for_game(game.path()).is_ok());
    }

    #[test]
    fn lease_follows_directory_between_instances_not_name_or_level_file() {
        #[cfg(unix)]
        if !super::super::in_lock_test_child() {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let a = root.path().join("one");
        let b = root.path().join("two");
        let first = save(&a, "Valley");
        let second = save(&b, "Valley");
        let held = for_game(&a).unwrap();
        assert!(for_game(&b).is_ok());
        fs::rename(first.join("level.dat"), first.join("level.dat_old")).unwrap();
        fs::write(first.join("level.dat"), b"updated").unwrap();
        let moved = b.join("saves/Renamed");
        fs::rename(&first, &moved).unwrap();
        save(&a, "Valley");
        assert!(for_game(&a).is_ok());
        assert_eq!(for_game(&b).unwrap_err().kind(), ErrorKind::WouldBlock);
        assert!(write(&second).is_ok());
        assert!(read(&moved).is_err());
        drop(held);
        assert_eq!(for_game(&b).unwrap().len(), 2);
    }

    #[test]
    fn reserves_all_menu_candidates_without_touching_native_locks() {
        #[cfg(unix)]
        if !super::super::in_lock_test_child() {
            return;
        }
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        assert!(for_game(game).unwrap().is_empty());
        assert!(!game.join("saves").exists());
        let one = save(game, "One");
        let two = save(game, "Two");
        let old = save(game, "Recovery");
        fs::rename(old.join("level.dat"), old.join("level.dat_old")).unwrap();
        fs::create_dir(game.join("saves/Empty")).unwrap();
        fs::write(game.join("saves/notes"), b"not a world").unwrap();
        let session = two.join("session.lock");
        fs::write(&session, b"stale").unwrap();
        let held = for_game(game).unwrap();
        assert_eq!(held.len(), 3);
        for world in [&one, &two, &old] {
            assert!(write(world).is_err());
        }
        assert!(!one.join("session.lock").exists());
        assert_eq!(fs::read(&session).unwrap(), b"stale");
        let native = worlds::lock_session(&session).unwrap().unwrap();
        drop((native, held));
        let busy = File::open(&session).unwrap();
        busy.try_lock().unwrap();
        let error = for_game(game).unwrap_err().to_string();
        assert!(
            error.contains("Two") && error.contains("Close the world"),
            "{error}"
        );
        assert!(write(&one).is_ok());
        assert!(write(&two).is_ok());
        drop(busy);
        assert!(for_game(game).is_ok());
    }

    #[test]
    fn malformed_storage_and_session_only_saves_fail_closed() {
        #[cfg(unix)]
        if !super::super::in_lock_test_child() {
            return;
        }
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        fs::write(game.join("saves"), b"wrong type").unwrap();
        assert!(for_game(game).is_err());
        fs::remove_file(game.join("saves")).unwrap();
        let world = save(game, "Partial");
        fs::remove_file(world.join("level.dat")).unwrap();
        let session = world.join("session.lock");
        fs::create_dir(&session).unwrap();
        assert!(for_game(game).is_err());
        fs::remove_dir(&session).unwrap();
        let busy = File::create_new(&session).unwrap();
        busy.try_lock().unwrap();
        assert!(for_game(game).is_err());
        drop(busy);
        assert_eq!(for_game(game).unwrap().len(), 1);
        fs::create_dir(world.join("level.dat")).unwrap();
        assert!(for_game(game).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_linked_saves_world_markers_and_session_instead_of_skipping() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let source = save(root.path(), "Original");
        let target = root.path().join("other");
        fs::create_dir(&target).unwrap();
        let saves = target.join("saves");
        symlink(source.parent().unwrap(), &saves).unwrap();
        assert!(for_game(&target).is_err());
        assert!(read(&saves.join("Original")).is_err());
        fs::remove_file(&saves).unwrap();
        fs::create_dir(&saves).unwrap();
        let alias = saves.join("Alias");
        symlink(&source, &alias).unwrap();
        assert!(for_game(&target).is_err());
        assert!(write(&alias).is_err());
        fs::remove_file(&alias).unwrap();
        fs::create_dir(&alias).unwrap();
        for name in ["level.dat", "level.dat_old", "session.lock"] {
            let path = alias.join(name);
            symlink(source.join("missing"), &path).unwrap();
            assert!(for_game(&target).is_err());
            fs::remove_file(&path).unwrap();
            fs::hard_link(source.join("level.dat"), &path).unwrap();
            assert!(for_game(&target).is_err());
            fs::remove_file(path).unwrap();
        }
        assert_eq!(fs::read(source.join("level.dat")).unwrap(), b"damaged NBT");
    }

    #[test]
    fn only_one_concurrent_writer_wins_then_releases() {
        #[cfg(unix)]
        if !super::super::in_lock_test_child() {
            return;
        }
        let game = tempfile::tempdir().unwrap();
        let world = save(game.path(), "Race");
        let barrier = std::sync::Barrier::new(8);
        std::thread::scope(|scope| {
            let writers: Vec<_> = (0..8)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        write(&world)
                    })
                })
                .collect();
            // Join handles retain successful leases until all attempts finish.
            let results: Vec<_> = writers.into_iter().map(|w| w.join().unwrap()).collect();
            assert_eq!(results.iter().filter(|r| r.is_ok()).count(), 1);
            assert!(
                results
                    .iter()
                    .filter_map(|r| r.as_ref().err())
                    .all(|e| e.kind() == ErrorKind::WouldBlock)
            );
        });
        assert!(write(&world).is_ok());
    }

    #[test]
    fn native_record_lock_in_another_process_blocks_launch() {
        const PROBE: &str = "DIMENSIONS_NATIVE_LOCK_PROBE";
        if let Some(game) = std::env::var_os(PROBE) {
            let error = for_game(Path::new(&game)).unwrap_err();
            assert!(error.to_string().contains("Close the world"), "{error}");
            return;
        }
        let game = tempfile::tempdir().unwrap();
        let world = save(game.path(), "Busy");
        let session = world.join("session.lock");
        fs::write(&session, b"active").unwrap();
        let native = worlds::lock_session(&session).unwrap().unwrap();
        let thread = std::thread::current();
        let name = thread.name().unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name])
            .env(PROBE, game.path())
            .output()
            .unwrap();
        assert!(
            output.status.success() && String::from_utf8_lossy(&output.stdout).contains(name),
            "{output:?}"
        );
        drop(native);
        assert!(for_game(game.path()).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn failed_spawn_releases_and_detached_child_retains_only_its_worlds() {
        use std::process::Stdio;
        if !super::super::in_lock_test_child() {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let game = root.join("first");
        let a = save(&game, "One");
        let b = save(&game, "Two");
        let lock = super::super::lock(&game).unwrap();
        let missing = Command::new(root.join("missing-java"));
        assert!(spawn(missing, root, &lock, &for_game(&game).unwrap()).is_err());
        let other = save(&root.join("second"), "One");
        let unrelated = write(&other).unwrap();
        let leases = for_game(&game).unwrap();
        let mut cmd = Command::new("/bin/cat");
        cmd.stdin(Stdio::piped()).stdout(Stdio::null());
        let mut child = spawn(cmd, root, &lock, &leases).unwrap();
        drop((leases, lock, unrelated));
        assert!(child.try_wait().unwrap().is_none());
        assert!(write(&other).is_ok());
        assert!(write(&a).is_err());
        assert!(read(&b).is_err());
        assert!(child.wait().unwrap().success());
        assert_eq!(for_game(&game).unwrap().len(), 2);
    }
}
