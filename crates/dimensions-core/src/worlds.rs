use flate2::read::GzDecoder;
use std::{
    fs::{self, File, Metadata},
    io::{self, ErrorKind, Read},
    path::Path,
    time::UNIX_EPOCH,
};

#[derive(Debug)]
pub struct World {
    pub folder: String,
    pub name: String,
    pub icon: Option<String>,
    pub modified: i64,
    pub backup: bool,
}

fn metadata(path: &Path) -> io::Result<Metadata> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
        return Err(io::Error::other("Unexpected reparse point in world"));
    }
    #[cfg(unix)]
    if meta.is_file() && std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
        return Err(io::Error::other("Unexpected hard link in world"));
    }
    if !meta.is_dir() && !meta.is_file() {
        return Err(io::Error::other(format!(
            "Unexpected link or special file: {}",
            path.display()
        )));
    }
    Ok(meta)
}

fn directory(path: &Path) -> io::Result<()> {
    if !metadata(path)?.is_dir() {
        return Err(io::Error::other(format!(
            "Not a folder: {}",
            path.display()
        )));
    }
    Ok(())
}

fn valid_folder(folder: &str) -> bool {
    !matches!(folder, "" | "." | "..")
        && !folder.contains(['/', '\\', ':'])
        && !folder.chars().any(char::is_control)
        && !(cfg!(windows) && folder.ends_with(['.', ' ']))
}

pub fn list(game: &Path) -> Result<Vec<World>, String> {
    let mut worlds = Vec::new();
    match directory(game) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(worlds),
        Err(e) => return Err(e.to_string()),
        Ok(()) => (),
    }
    for (root, backup) in [("saves", false), ("backups", true)] {
        let path = game.join(root);
        match directory(&path) {
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e.to_string()),
            Ok(()) => (),
        }
        scan(&path, backup, &mut worlds).map_err(|e| e.to_string())?;
    }
    worlds.sort_unstable_by(|a, b| {
        a.backup
            .cmp(&b.backup)
            .then_with(|| b.modified.cmp(&a.modified))
            .then_with(|| a.folder.cmp(&b.folder))
    });
    Ok(worlds)
}

fn scan(root: &Path, backup: bool, worlds: &mut Vec<World>) -> io::Result<()> {
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let Ok(folder) = entry.file_name().into_string() else {
            continue;
        };
        let path = entry.path();
        if !valid_folder(&folder) || !metadata(&path)?.is_dir() {
            continue;
        }
        let level = path.join("level.dat");
        let meta = match metadata(&level) {
            Ok(meta) if meta.is_file() => meta,
            Ok(_) => continue,
            Err(e) if e.kind() == ErrorKind::NotFound => continue,
            Err(e) => return Err(e),
        };
        let icon = path.join("icon.png");
        let icon = match metadata(&icon) {
            Ok(meta) if meta.is_file() => icon.to_str().map(str::to_owned),
            Ok(_) => None,
            Err(e) if e.kind() == ErrorKind::NotFound => None,
            Err(e) => return Err(e),
        };
        worlds.push(World {
            name: level_name(&level).unwrap_or_else(|| folder.clone()),
            folder,
            icon,
            modified: meta
                .modified()?
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs() as i64,
            backup,
        });
    }
    Ok(())
}

// Java edition stores Data.LevelName in a gzip-compressed, big-endian NBT compound.
// A damaged or unusually large level.dat must not hide a save that can still be backed up.
fn level_name(path: &Path) -> Option<String> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    GzDecoder::new(File::open(path).ok()?.take(LIMIT))
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let mut data = bytes.as_slice();
    if data.len() as u64 > LIMIT || byte(&mut data)? != 10 {
        return None;
    }
    string(&mut data)?;
    for (expected, name) in [(10, b"Data".as_slice()), (8, b"LevelName".as_slice())] {
        loop {
            let tag = byte(&mut data)?;
            if tag == 0 {
                return None;
            }
            if string(&mut data)? == name && tag == expected {
                break;
            }
            skip(&mut data, tag, 0)?;
        }
    }
    let name = java_string(string(&mut data)?)?;
    (!name.trim().is_empty()).then_some(name)
}

fn byte(data: &mut &[u8]) -> Option<u8> {
    data.split_off_first().copied()
}

fn string<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
    let len = u16::from_be_bytes(data.split_off(..2)?.try_into().ok()?);
    data.split_off(..usize::from(len))
}

// Java's modified UTF-8 encodes supplementary characters as two surrogate triples.
fn java_string(mut bytes: &[u8]) -> Option<String> {
    let mut result = String::with_capacity(bytes.len());
    loop {
        let error = match std::str::from_utf8(bytes) {
            Ok(valid) => {
                result.push_str(valid);
                return Some(result);
            }
            Err(error) => error,
        };
        let (valid, rest) = bytes.split_at(error.valid_up_to());
        result.push_str(std::str::from_utf8(valid).ok()?);
        match rest {
            [0xc0, 0x80, tail @ ..] => {
                result.push('\0');
                bytes = tail;
            }
            [
                0xed,
                a @ 0xa0..=0xaf,
                b @ 0x80..=0xbf,
                0xed,
                c @ 0xb0..=0xbf,
                d @ 0x80..=0xbf,
                tail @ ..,
            ] => {
                let high = (u32::from(a & 15) << 6) | u32::from(b & 63);
                let low = (u32::from(c & 15) << 6) | u32::from(d & 63);
                result.push(char::from_u32(0x10000 + (high << 10) + low)?);
                bytes = tail;
            }
            _ => return None,
        }
    }
}

fn skip(data: &mut &[u8], tag: u8, depth: usize) -> Option<()> {
    if depth > 64 {
        return None;
    }
    let size = match tag {
        1 => 1,
        2 => 2,
        3 | 5 => 4,
        4 | 6 => 8,
        8 => return string(data).map(|_| ()),
        7 | 9 | 11 | 12 => {
            let item = if tag == 9 { byte(data)? } else { 0 };
            let count = i32::from_be_bytes(data.split_off(..4)?.try_into().ok()?);
            let count = usize::try_from(count).ok()?;
            if tag == 9 {
                for _ in 0..count {
                    skip(data, item, depth + 1)?;
                }
                return Some(());
            }
            count.checked_mul(match tag {
                7 => 1,
                11 => 4,
                _ => 8,
            })?
        }
        10 => loop {
            let child = byte(data)?;
            if child == 0 {
                return Some(());
            }
            string(data)?;
            skip(data, child, depth + 1)?;
        },
        _ => return None,
    };
    data.split_off(..size).map(|_| ())
}

pub fn copy(game: &Path, folder: &str, target: &Path, action: &str) -> Result<(), String> {
    let (source, destination, root) = match action {
        "backup" => ("saves", game, "backups"),
        "restore" => ("backups", game, "saves"),
        "copy" => ("saves", target, "saves"),
        _ => return Err("Unknown world action".into()),
    };
    if !valid_folder(folder) {
        return Err("Invalid world folder".into());
    }
    copy_world(game, source, folder, destination, root).map_err(|e| e.to_string())
}

fn copy_world(
    game: &Path,
    source: &str,
    folder: &str,
    destination: &Path,
    root: &str,
) -> io::Result<()> {
    directory(game)?;
    let parent = game.join(source);
    directory(&parent)?;
    let world = parent.join(folder);
    directory(&world)?;
    if !metadata(&world.join("level.dat"))?.is_file() {
        return Err(io::Error::other("Missing world data"));
    }
    let _session = session(&world)?;
    directory(destination)?;
    if destination
        .canonicalize()?
        .starts_with(world.canonicalize()?)
    {
        return Err(io::Error::other("Cannot copy a world into itself"));
    }
    let output = destination.join(root);
    match fs::create_dir(&output) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => directory(&output)?,
        result => result?,
    }
    // Keep level.dat one level below the temporary folder so even a crashed
    // transfer is never recognized as a world by Minecraft or the launcher.
    let stage = tempfile::tempdir_in(&output)?;
    let staged = stage.path().join("world");
    copy_tree(&world, &staged, 0)?;
    let mut path = output.join(folder);
    let mut index = 1;
    loop {
        match move_new(&staged, &path) {
            Err(e) if e.kind() == ErrorKind::AlreadyExists => {
                index += 1;
                let suffix = format!(" ({index})");
                let base = &folder[..folder.floor_char_boundary(255 - suffix.len())];
                path.set_file_name(format!("{base}{suffix}"));
            }
            result => return result,
        }
    }
}

// session.lock remains after a normal exit. Hold the lock, not just an existence
// check, until publication. Do not create a file in a save that lacks one.
fn session(world: &Path) -> io::Result<Option<File>> {
    let path = world.join("session.lock");
    match metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        Ok(meta) if meta.is_file() => (),
        Ok(_) => return Err(io::Error::other("Invalid world session lock")),
        Err(e) => return Err(e),
    }
    let file = File::options().read(true).write(true).open(path)?;
    let busy = || io::Error::other("Close the world before copying it");
    file.try_lock().map_err(|_| busy())?;
    #[cfg(unix)]
    {
        use std::os::fd::AsRawFd;
        // Java FileChannel locks are POSIX record locks, distinct from flock
        // on Linux. On systems where they interact, release flock first.
        #[cfg(not(target_os = "linux"))]
        file.unlock()?;
        unsafe extern "C" {
            fn lockf(fd: i32, command: i32, len: i64) -> i32;
        }
        const F_TLOCK: i32 = 2;
        // SAFETY: The open descriptor is writable, positioned at byte zero,
        // and stays alive for the lifetime of the whole-file lock.
        if unsafe { lockf(file.as_raw_fd(), F_TLOCK, 0) } != 0 {
            return Err(busy());
        }
    }
    Ok(Some(file))
}

fn copy_tree(from: &Path, to: &Path, depth: usize) -> io::Result<()> {
    if depth > 64 {
        return Err(io::Error::other("World folder nesting exceeds 64 levels"));
    }
    let before = metadata(from)?;
    if before.is_dir() {
        fs::create_dir(to)?;
        for entry in fs::read_dir(from)? {
            let entry = entry?;
            let name = entry.file_name();
            if depth == 0 && name == "session.lock" {
                continue;
            }
            copy_tree(&entry.path(), &to.join(name), depth + 1)?;
        }
    } else {
        let mut input = File::open(from)?.take(before.len().saturating_add(1));
        if io::copy(&mut input, &mut File::create_new(to)?)? != before.len() {
            return Err(io::Error::other("World changed while copying"));
        }
    }
    let after = metadata(from)?;
    if before.modified()? != after.modified()? || before.len() != after.len() {
        return Err(io::Error::other("World changed while copying"));
    }
    Ok(())
}

// A normal rename can overwrite even an intervening empty directory.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::{
        ffi::{CString, c_char},
        os::unix::ffi::OsStrExt,
    };
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    #[cfg(target_os = "macos")]
    let result = {
        unsafe extern "C" {
            fn renamex_np(from: *const c_char, to: *const c_char, flags: u32) -> i32;
        }
        const RENAME_EXCL: u32 = 4;
        // SAFETY: Both NUL-terminated paths live through the call.
        unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_EXCL) }
    };
    #[cfg(target_os = "linux")]
    let result = {
        unsafe extern "C" {
            fn renameat2(
                fd: i32,
                from: *const c_char,
                dir: i32,
                to: *const c_char,
                flags: u32,
            ) -> i32;
        }
        const AT_FDCWD: i32 = -100;
        const RENAME_NOREPLACE: u32 = 1;
        // SAFETY: Both NUL-terminated paths live through the call.
        unsafe {
            renameat2(
                AT_FDCWD,
                from.as_ptr(),
                AT_FDCWD,
                to.as_ptr(),
                RENAME_NOREPLACE,
            )
        }
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let from = wide(from);
    let to = wide(to);
    // SAFETY: Both paths are NUL-terminated. No replace or cross-volume flags.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn move_new(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::other("Exclusive folder moves are not supported"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::{io::Write, path::PathBuf};

    fn save(game: &Path) -> PathBuf {
        let world = game.join("saves/Valley");
        fs::create_dir_all(world.join("region")).unwrap();
        fs::write(world.join("region/r.0.0.mca"), b"original").unwrap();
        fs::write(world.join("level.dat"), b"damaged").unwrap();
        world
    }

    #[test]
    fn lists_only_worlds_and_reads_the_data_compound_not_decoy_tags() {
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        assert!(list(game).unwrap().is_empty());
        let world = save(game);
        fs::create_dir(game.join("saves/empty")).unwrap();
        assert_eq!(list(game).unwrap()[0].name, "Valley");
        let mut level = GzEncoder::new(Vec::new(), Compression::fast());
        level
            .write_all(b"\x0a\0\0\x08\0\x09LevelName\0\x03bad\x0a\0\x04Data")
            .unwrap();
        level
            .write_all(b"\x09\0\x01x\x0a\0\0\0\x01\x0b\0\x01y\0\0\0\x01\0\0\0\x02\0")
            .unwrap();
        level
            .write_all(b"\x08\0\x09LevelName\0\x0bLake \xed\xa1\x80\xed\xb0\x80\0\0")
            .unwrap();
        fs::write(world.join("level.dat"), level.finish().unwrap()).unwrap();
        let icon = world.join("icon.png");
        fs::write(&icon, b"icon").unwrap();
        let worlds = list(game).unwrap();
        assert_eq!(worlds.len(), 1);
        assert_eq!(worlds[0].name, "Lake \u{20000}");
        assert_eq!(worlds[0].icon.as_deref(), icon.to_str());
        assert!(worlds[0].modified > 0);
    }

    #[test]
    fn snapshots_restore_independently_and_never_replace_existing_folders() {
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        let world = save(game);
        let region = "region/r.0.0.mca";
        fs::write(world.join("session.lock"), b"stale").unwrap();
        copy(game, "Valley", game, "backup").unwrap();
        fs::write(world.join(region), b"changed").unwrap();
        copy(game, "Valley", game, "backup").unwrap();
        let worlds = list(game).unwrap();
        assert_eq!(worlds.iter().filter(|w| w.backup).count(), 2);
        assert!(!game.join("backups/Valley/session.lock").exists());
        fs::create_dir(game.join("saves/Valley (2)")).unwrap();
        copy(game, "Valley", game, "restore").unwrap();
        assert_eq!(fs::read(world.join(region)).unwrap(), b"changed");
        assert!(!game.join("saves/Valley (2)/level.dat").exists());
        assert_eq!(
            fs::read(game.join("saves/Valley (3)").join(region)).unwrap(),
            b"original"
        );
        assert_eq!(
            fs::read(game.join("backups/Valley").join(region)).unwrap(),
            b"original"
        );
        let other = tempfile::tempdir().unwrap();
        copy(game, "Valley", other.path(), "copy").unwrap();
        assert_eq!(
            fs::read(other.path().join("saves/Valley").join(region)).unwrap(),
            b"changed"
        );
    }

    #[test]
    fn refuses_active_saves_invalid_actions_and_path_escapes() {
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        let world = save(game);
        for folder in [
            "",
            ".",
            "..",
            "../saves/Valley",
            "./Valley",
            "a\\b",
            "C:foo",
        ] {
            assert!(copy(game, folder, game, "backup").is_err());
        }
        assert!(copy(game, "Valley", game, "delete").is_err());
        assert!(copy(game, "Valley", &world, "copy").is_err());
        let lock = File::create_new(world.join("session.lock")).unwrap();
        lock.lock().unwrap();
        assert!(copy(game, "Valley", game, "backup").is_err());
        assert!(!game.join("backups").exists());
        drop(lock);
        copy(game, "Valley", game, "backup").unwrap();
        assert!(game.join("backups/Valley/level.dat").is_file());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_links_without_publishing_partial_data() {
        use std::os::unix::fs::symlink;
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        let world = save(game);
        let outside = tempfile::tempdir().unwrap();
        symlink(outside.path(), world.join("region/link")).unwrap();
        assert!(copy(game, "Valley", game, "backup").is_err());
        assert_eq!(fs::read_dir(game.join("backups")).unwrap().count(), 0);
        fs::remove_file(world.join("region/link")).unwrap();
        symlink(&world, game.join("backups/linked")).unwrap();
        assert!(copy(game, "linked", game, "restore").is_err());
        fs::remove_file(game.join("backups/linked")).unwrap();
        symlink(outside.path(), game.join("saves/Valley/icon.png")).unwrap();
        assert!(list(game).is_err());
        fs::remove_file(world.join("icon.png")).unwrap();
        let target = tempfile::tempdir().unwrap();
        symlink(outside.path(), target.path().join("saves")).unwrap();
        assert!(copy(game, "Valley", target.path(), "copy").is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
    }
}
