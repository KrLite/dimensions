use crate::preferences::checked_metadata;
use flate2::read::GzDecoder;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, Metadata},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(crate) mod branch;
mod datapacks;
pub(crate) mod projection;
mod recovery;
pub use datapacks::{download_datapack, import_datapack, list_datapacks, toggle_datapack};
pub use recovery::{backup_external, restore_external};

#[derive(Debug)]
pub struct World {
    pub folder: String,
    pub name: String,
    pub mode: Option<i32>,
    pub difficulty: Option<i32>,
    pub played: Option<i64>,
    pub icon: Option<String>,
    pub modified: i64,
    pub backup: bool,
}

pub(super) fn metadata(path: &Path) -> io::Result<Metadata> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
        return Err(io::Error::other("Unexpected reparse point"));
    }
    #[cfg(unix)]
    if meta.is_file() && std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
        return Err(io::Error::other("Unexpected hard link"));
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
    if !checked_metadata(path)?.is_dir() {
        return Err(io::Error::other(format!(
            "Not a folder: {}",
            path.display()
        )));
    }
    Ok(())
}

pub(crate) fn valid_folder(folder: &str) -> bool {
    #[cfg(windows)]
    {
        let stem = folder.split('.').next().unwrap().trim_end();
        if folder.ends_with(['.', ' '])
            || folder.contains(['<', '>', '"', '|', '?', '*'])
            || ["con", "prn", "aux", "nul", "conin$", "conout$"]
                .iter()
                .any(|name| stem.eq_ignore_ascii_case(name))
            || stem.split_at_checked(3).is_some_and(|(prefix, number)| {
                (prefix.eq_ignore_ascii_case("com") || prefix.eq_ignore_ascii_case("lpt"))
                    && matches!(
                        number,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
            })
        {
            return false;
        }
    }
    !matches!(folder, "" | "." | "..")
        && !folder.contains(['/', '\\', ':'])
        && !folder.chars().any(char::is_control)
}

// A link or FIFO can replace a regular file between inspection and open.
pub(super) fn open_file(path: &Path, write: bool) -> io::Result<File> {
    let mut options = File::options();
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        libc::O_NOFOLLOW | libc::O_NONBLOCK,
    );
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(
        &mut options,
        windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
    );
    let file = options.read(true).write(write).open(path)?;
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, GetFileInformationByHandle,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: The handle and output buffer live through the synchronous query.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 || info.nNumberOfLinks != 1 {
            return Err(io::Error::other("Unexpected link"));
        }
    }
    Ok(file)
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
        let details = level_details(&level).unwrap_or_default();
        worlds.push(World {
            name: details.name.unwrap_or_else(|| folder.clone()),
            mode: details.mode,
            difficulty: details.difficulty,
            played: details.played,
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

#[derive(Default)]
struct LevelDetails {
    name: Option<String>,
    mode: Option<i32>,
    difficulty: Option<i32>,
    played: Option<i64>,
}

pub(crate) fn level_name(path: &Path) -> Option<String> {
    level_details(path)?.name
}

// Java edition stores Data in a gzip-compressed, big-endian NBT compound.
// A damaged or unusually large level.dat must not hide a save that can still be backed up.
fn level_details(path: &Path) -> Option<LevelDetails> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let mut bytes = Vec::new();
    GzDecoder::new(open_file(path, false).ok()?.take(LIMIT))
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    let mut data = bytes.as_slice();
    if data.len() as u64 > LIMIT || byte(&mut data)? != 10 {
        return None;
    }
    string(&mut data)?;
    loop {
        let tag = byte(&mut data)?;
        if tag == 0 {
            return None;
        }
        if string(&mut data)? == b"Data" && tag == 10 {
            return parse_details(data);
        }
        skip(&mut data, tag, 0)?;
    }
}

fn parse_details(mut data: &[u8]) -> Option<LevelDetails> {
    let mut details = LevelDetails::default();
    loop {
        let tag = byte(&mut data)?;
        if tag == 0 {
            return Some(details);
        }
        match (tag, string(&mut data)?) {
            (8, b"LevelName") => {
                details.name = java_string(string(&mut data)?).filter(|s| !s.trim().is_empty());
            }
            (3, b"GameType") => {
                details.mode = Some(i32::from_be_bytes(data.split_off(..4)?.try_into().ok()?));
            }
            (1, b"Difficulty") => details.difficulty = Some(i32::from(byte(&mut data)? as i8)),
            (4, b"LastPlayed") => {
                let millis = i64::from_be_bytes(data.split_off(..8)?.try_into().ok()?);
                details.played = Some(millis.div_euclid(1000));
            }
            _ => skip(&mut data, tag, 0)?,
        }
    }
}

pub(super) fn byte(data: &mut &[u8]) -> Option<u8> {
    data.split_off_first().copied()
}

pub(super) fn string<'a>(data: &mut &'a [u8]) -> Option<&'a [u8]> {
    let len = u16::from_be_bytes(data.split_off(..2)?.try_into().ok()?);
    data.split_off(..usize::from(len))
}

// Java's modified UTF-8 encodes supplementary characters as two surrogate triples.
pub(super) fn java_string(mut bytes: &[u8]) -> Option<String> {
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

pub(super) fn skip(data: &mut &[u8], tag: u8, depth: usize) -> Option<()> {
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
                if count > data.len() {
                    return None;
                }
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

pub fn copy(game: &Path, folder: &str, target: &Path, action: &str) -> Result<String, String> {
    let (source, destination, root) = match action {
        "backup" => ("saves", game, "backups"),
        "restore" => ("backups", game, "saves"),
        "copy" => {
            separate_roots(game, target).map_err(|e| e.to_string())?;
            ("saves", target, "saves")
        }
        _ => return Err("Unknown world action".into()),
    };
    if !valid_folder(folder) {
        return Err("Invalid world folder".into());
    }
    copy_world(game, source, folder, destination, root).map_err(|e| e.to_string())
}

fn separate_roots(first: &Path, second: &Path) -> io::Result<()> {
    directory(first)?;
    directory(second)?;
    let a = first.canonicalize()?;
    let b = second.canonicalize()?;
    if a.starts_with(&b) || b.starts_with(&a) {
        return Err(io::Error::other("Choose separate, non-nested folders"));
    }
    // Canonical paths alone don't identify aliases through Unix bind mounts.
    #[cfg(unix)]
    for (root, other) in [(&a, &b), (&b, &a)] {
        let root = metadata(root)?;
        for parent in other.ancestors() {
            if same_directory(&root, &metadata(parent)?)? {
                return Err(io::Error::other("Choose separate, non-nested folders"));
            }
        }
    }
    Ok(())
}

fn copy_world(
    game: &Path,
    source: &str,
    folder: &str,
    destination: &Path,
    root: &str,
) -> io::Result<String> {
    let world = game.join(source).join(folder);
    directory(&world)?;
    let _lease = crate::runtime::world_lease::read(&world)?;
    let lock = session(&world.join("session.lock"))?;
    StagedWorld::new(&world, &destination.join(root), lock.as_ref())?.publish(folder)
}

const CHANGED: &str = "World changed while copying";

#[derive(PartialEq, Eq)]
struct Stamp {
    directory: bool,
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
    #[cfg(windows)]
    created: SystemTime,
}

impl Stamp {
    fn new(meta: Metadata) -> io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            directory: meta.is_dir(),
            len: meta.len(),
            modified: meta.modified()?,
            #[cfg(unix)]
            identity: (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec()),
            #[cfg(windows)]
            created: meta.created()?,
        })
    }

    fn check(&self, meta: Metadata) -> io::Result<()> {
        if *self != Self::new(meta)? {
            return Err(io::Error::other(CHANGED));
        }
        Ok(())
    }
}

fn session_stamp(path: &Path) -> io::Result<Option<Stamp>> {
    match metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Ok(meta) if meta.is_file() => Stamp::new(meta).map(Some),
        Ok(_) => Err(io::Error::other("Invalid world session lock")),
        Err(e) => Err(e),
    }
}

// A stale session.lock is normal. Never create one or reopen it for verification:
// closing another descriptor for the same file would release POSIX record locks.
fn session(path: &Path) -> io::Result<Option<(File, Stamp)>> {
    let Some(stamp) = session_stamp(path)? else {
        return Ok(None);
    };
    let file = open_file(path, true)?;
    stamp.check(file.metadata()?)?;
    lock_native(&file)?;
    Ok(Some((file, stamp)))
}

fn lock_native(file: &File) -> io::Result<()> {
    let busy = || io::Error::other("Close the world before continuing");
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
    Ok(())
}

pub(crate) fn lock_session(path: &Path) -> io::Result<Option<File>> {
    Ok(session(path)?.map(|(file, _)| file))
}

fn walk(
    path: PathBuf,
    depth: usize,
    visit: &mut impl FnMut(PathBuf, Stamp) -> io::Result<()>,
) -> io::Result<()> {
    if depth > 64 {
        return Err(io::Error::other("World folder nesting exceeds 64 levels"));
    }
    #[cfg(windows)]
    if !path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(valid_folder)
    {
        return Err(io::Error::other("Invalid world entry"));
    }
    let stamp = Stamp::new(metadata(&path)?)?;
    if stamp.directory {
        for entry in fs::read_dir(&path)? {
            walk(entry?.path(), depth + 1, visit)?;
        }
        stamp.check(metadata(&path)?)?;
    }
    visit(path, stamp)
}

type Checksum = sha2::digest::Output<Sha256>;

// Hash the bytes actually transferred, then independently re-read both files.
fn content(path: &Path, stamp: &Stamp, mut out: impl Write) -> io::Result<Checksum> {
    let mut file = open_file(path, false)?;
    stamp.check(file.metadata()?)?;
    let mut hash = Sha256::new();
    let mut remaining = stamp.len;
    let mut buffer = [0; 64 * 1024];
    while remaining > 0 {
        crate::operation::checkpoint().map_err(io::Error::other)?;
        let n = remaining.min(buffer.len() as u64) as usize;
        file.read_exact(&mut buffer[..n])?;
        hash.update(&buffer[..n]);
        out.write_all(&buffer[..n])?;
        remaining -= n as u64;
    }
    stamp.check(file.metadata()?)?;
    Ok(hash.finalize())
}

struct Entry {
    source: Stamp,
    copied: Option<Stamp>,
    checksum: Option<Checksum>,
}

struct Snapshot<'a> {
    source: &'a Path,
    session: Option<&'a (File, Stamp)>,
    entries: BTreeMap<PathBuf, Entry>,
}

impl<'a> Snapshot<'a> {
    fn capture(source: &'a Path, session: Option<&'a (File, Stamp)>) -> io::Result<Self> {
        directory(source)?;
        let level = Stamp::new(metadata(&source.join("level.dat"))?)?;
        if level.directory {
            return Err(io::Error::other("Missing world data"));
        }
        // Capture all entries before reading any file. Path order puts parents first.
        let mut entries = BTreeMap::new();
        walk(source.to_owned(), 0, &mut |path, stamp| {
            let relative = path.strip_prefix(source).map_err(io::Error::other)?;
            entries.insert(
                relative.to_owned(),
                Entry {
                    source: stamp,
                    copied: None,
                    checksum: None,
                },
            );
            Ok(())
        })?;
        if entries.get(Path::new("level.dat")).map(|e| &e.source) != Some(&level)
            || entries
                .remove(Path::new("session.lock"))
                .as_ref()
                .map(|e| &e.source)
                != session.map(|(_, stamp)| stamp)
        {
            return Err(io::Error::other(CHANGED));
        }
        Ok(Self {
            source,
            session,
            entries,
        })
    }

    fn check_lock(&self) -> io::Result<()> {
        if session_stamp(&self.source.join("session.lock"))?.as_ref()
            != self.session.map(|(_, stamp)| stamp)
        {
            return Err(io::Error::other(CHANGED));
        }
        Ok(())
    }

    fn stage(mut self, output: &Path) -> io::Result<StagedWorld<'a>> {
        self.check_lock()?;
        // A crashed transfer must not look like a world to Minecraft or the launcher.
        let mut stage = Stage::new(output)?;
        let staged = stage.path().join("world");
        for (relative, entry) in &mut self.entries {
            let path = self.source.join(relative);
            let stamp = &entry.source;
            stamp.check(checked_metadata(&path)?)?;
            let to = staged.join(relative);
            directory(to.parent().unwrap())?;
            if stamp.directory {
                fs::create_dir(&to)?;
                if relative.as_os_str().is_empty() {
                    stage.world = Some(metadata(&staged)?);
                }
            } else {
                let mut output = File::create_new(&to)?;
                if entry.checksum.is_some() {
                    // Restoration already hashed the source before any writes.
                    // Keep that digest pinned through both publication checks.
                    let input = open_file(&path, false)?;
                    stamp.check(input.metadata()?)?;
                    if io::copy(&mut input.take(stamp.len), &mut output)? != stamp.len {
                        return Err(io::Error::other(CHANGED));
                    }
                } else {
                    entry.checksum = Some(content(&path, stamp, &output)?);
                }
                output.sync_all()?;
                drop(output);
                let copied = Stamp::new(metadata(&to)?)?;
                if copied.directory || copied.len != stamp.len {
                    return Err(io::Error::other(CHANGED));
                }
                entry.copied = Some(copied);
            }
        }
        // Directory timestamps settle only after the last child is created.
        for (relative, entry) in &mut self.entries {
            if entry.source.directory {
                entry.copied = Some(Stamp::new(metadata(&staged.join(relative))?)?);
            }
        }
        Ok(StagedWorld {
            snapshot: self,
            stage,
        })
    }
}

fn ensure_output(output: &Path) -> io::Result<()> {
    let parent = output
        .parent()
        .ok_or_else(|| io::Error::other("Invalid world root"))?;
    directory(parent)?;
    match fs::create_dir(output) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => directory(output),
        result => result,
    }
}

struct StagedWorld<'a> {
    snapshot: Snapshot<'a>,
    stage: Stage,
}

impl<'a> StagedWorld<'a> {
    fn new(
        source: &'a Path,
        output: &Path,
        session: Option<&'a (File, Stamp)>,
    ) -> io::Result<Self> {
        ensure_output(output)?;
        Snapshot::capture(source, session)?.stage(output)
    }

    fn verify_tree(&self, root: &Path, source: bool) -> io::Result<()> {
        directory(root)?;
        let mut seen = 0;
        walk(root.to_owned(), 0, &mut |path, stamp| {
            let relative = path.strip_prefix(root).map_err(io::Error::other)?;
            if source && relative == Path::new("session.lock") {
                return Ok(());
            }
            let entry = self
                .snapshot
                .entries
                .get(relative)
                .ok_or_else(|| io::Error::other(CHANGED))?;
            let matches = if source {
                entry.source == stamp
            } else {
                entry.source.directory == stamp.directory && entry.copied.as_ref() == Some(&stamp)
            };
            if !matches
                || (!stamp.directory && Some(content(&path, &stamp, io::sink())?) != entry.checksum)
            {
                return Err(io::Error::other(CHANGED));
            }
            seen += 1;
            Ok(())
        })?;
        if seen != self.snapshot.entries.len() {
            return Err(io::Error::other(CHANGED));
        }
        Ok(())
    }

    fn verify(&self, check: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        self.stage.check()?;
        let staged = self.stage.path().join("world");
        self.verify_tree(&staged, false)?;
        self.verify_tree(self.snapshot.source, true)?;
        check()?;
        // Recheck the first files after hashing the last, without reopening the lock.
        self.stage.check()?;
        directory(self.snapshot.source)?;
        for (relative, entry) in &self.snapshot.entries {
            entry
                .source
                .check(metadata(&self.snapshot.source.join(relative))?)?;
            if let Some(copied) = &entry.copied {
                copied.check(metadata(&staged.join(relative))?)?;
            }
        }
        self.snapshot.check_lock()?;
        self.stage.check()
    }

    fn publish(self, folder: &str) -> io::Result<String> {
        self.publish_checked(folder, &self.stage.path().join("world"), || Ok(()))
    }

    fn publish_checked(
        &self,
        folder: &str,
        staged: &Path,
        check: impl Fn() -> io::Result<()>,
    ) -> io::Result<String> {
        self.stage.check()?;
        let mut name = folder.to_owned();
        let mut path = self.stage.path().with_file_name(&name);
        let mut index = 1;
        loop {
            if let Err(e) = path.symlink_metadata() {
                if e.kind() != ErrorKind::NotFound {
                    return Err(e);
                }
                self.verify(&check)?;
                match move_new(staged, &path) {
                    Ok(()) => return Ok(name),
                    Err(e) if e.kind() == ErrorKind::AlreadyExists => (),
                    Err(e) => return Err(e),
                }
            }
            index += 1;
            let suffix = format!(" ({index})");
            let base = &folder[..folder.floor_char_boundary(255 - suffix.len())];
            name.clear();
            name.push_str(base);
            name.push_str(&suffix);
            path.set_file_name(&name);
        }
    }
}

fn same_directory(first: &Metadata, second: &Metadata) -> io::Result<bool> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok((first.dev(), first.ino()) == (second.dev(), second.ino()))
    }
    #[cfg(windows)]
    {
        Ok(first.created()? == second.created()?)
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(io::Error::other("Cannot identify world storage"))
    }
}

struct Stage {
    dir: tempfile::TempDir,
    meta: Metadata,
    parent: Metadata,
    world: Option<Metadata>,
}

impl Stage {
    fn new(parent: &Path) -> io::Result<Self> {
        let parent_meta = checked_metadata(parent)?;
        if !parent_meta.is_dir() {
            return Err(io::Error::other("Not a world directory"));
        }
        #[cfg(unix)]
        let dir = tempfile::Builder::new()
            .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .tempdir_in(parent)?;
        #[cfg(not(unix))]
        let dir = tempfile::tempdir_in(parent)?;
        let stage = Self {
            meta: checked_metadata(dir.path())?,
            dir,
            parent: parent_meta,
            world: None,
        };
        stage.check()?;
        Ok(stage)
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn check(&self) -> io::Result<()> {
        let meta = checked_metadata(self.path())?;
        let parent = metadata(self.path().parent().unwrap())?;
        if !same_directory(&self.meta, &meta)? || !same_directory(&self.parent, &parent)? {
            return Err(io::Error::other(CHANGED));
        }
        if let Some(world) = &self.world {
            match metadata(&self.path().join("world")) {
                Ok(current) if same_directory(world, &current)? => (),
                // Publishing a save moves just world/ out of the private stage.
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                _ => return Err(io::Error::other(CHANGED)),
            }
        }
        Ok(())
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // TempDir cleans up by path. Never recurse into a replacement directory.
        if self.check().is_err() {
            self.dir.disable_cleanup(true);
        }
    }
}

// A normal rename can overwrite even an intervening empty directory.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub(crate) fn move_new(from: &Path, to: &Path) -> io::Result<()> {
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
pub(crate) fn move_new(from: &Path, to: &Path) -> io::Result<()> {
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
pub(crate) fn move_new(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::other("Exclusive folder moves are not supported"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::io::Write;

    pub(super) fn save(game: &Path) -> PathBuf {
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
        let damaged = list(game).unwrap().pop().unwrap();
        assert_eq!(damaged.name, "Valley");
        assert_eq!(damaged.mode, None);
        assert_eq!(damaged.difficulty, None);
        assert_eq!(damaged.played, None);
        let mut level = GzEncoder::new(Vec::new(), Compression::fast());
        level
            .write_all(b"\x0a\0\0\x08\0\x09LevelName\0\x03bad\x0a\0\x04Data")
            .unwrap();
        level
            .write_all(b"\x09\0\x01x\x0a\0\0\0\x01\x0b\0\x01y\0\0\0\x01\0\0\0\x02\0")
            .unwrap();
        level.write_all(b"\x03\0\x08GameType\0\0\0\x01").unwrap();
        level
            .write_all(b"\x08\0\x09LevelName\0\x0bLake \xed\xa1\x80\xed\xb0\x80")
            .unwrap();
        level
            .write_all(b"\x01\0\x0aDifficulty\x03\x04\0\x0aLastPlayed")
            .unwrap();
        level
            .write_all(&1_700_000_000_987i64.to_be_bytes())
            .unwrap();
        level.write_all(b"\0\0").unwrap();
        fs::write(world.join("level.dat"), level.finish().unwrap()).unwrap();
        let icon = world.join("icon.png");
        fs::write(&icon, b"icon").unwrap();
        let worlds = list(game).unwrap();
        assert_eq!(worlds.len(), 1);
        assert_eq!(worlds[0].name, "Lake \u{20000}");
        assert_eq!(worlds[0].mode, Some(1));
        assert_eq!(worlds[0].difficulty, Some(3));
        assert_eq!(worlds[0].played, Some(1_700_000_000));
        assert_eq!(
            worlds[0].icon.as_deref().map(Path::new),
            Some(icon.as_path())
        );
        assert!(worlds[0].modified > 0);
    }

    #[test]
    fn ignores_nested_and_mistyped_details_without_losing_valid_fields() {
        let details = parse_details(
            b"\x0a\0\x01x\x01\0\x0aDifficulty\x02\0\
              \x08\0\x0aLastPlayed\0\x01x\x08\0\x09LevelName\0\x01\xff\
              \x03\0\x08GameType\0\0\0\0\0",
        )
        .unwrap();
        assert_eq!(details.name, None);
        assert_eq!(details.mode, Some(0));
        assert_eq!(details.difficulty, None);
        assert_eq!(details.played, None);
    }

    #[test]
    fn rejects_truncated_details_and_impossible_list_lengths() {
        assert!(parse_details(b"\x04\0\x0aLastPlayed\0\0\0\0").is_none());
        assert!(parse_details(b"\x09\0\x01x\x01\x7f\xff\xff\xff\0").is_none());
    }

    #[test]
    fn snapshots_restore_independently_and_never_replace_existing_folders() {
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        let world = save(game);
        let region = "region/r.0.0.mca";
        fs::write(world.join("session.lock"), b"stale").unwrap();
        assert_eq!(copy(game, "Valley", game, "backup").unwrap(), "Valley");
        fs::write(world.join(region), b"changed").unwrap();
        assert_eq!(copy(game, "Valley", game, "backup").unwrap(), "Valley (2)");
        let worlds = list(game).unwrap();
        assert_eq!(worlds.iter().filter(|w| w.backup).count(), 2);
        assert!(!game.join("backups/Valley/session.lock").exists());
        fs::create_dir(game.join("saves/Valley (2)")).unwrap();
        assert_eq!(copy(game, "Valley", game, "restore").unwrap(), "Valley (3)");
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
        assert_eq!(
            copy(game, "Valley", other.path(), "copy").unwrap(),
            "Valley"
        );
        assert_eq!(
            fs::read(other.path().join("saves/Valley").join(region)).unwrap(),
            b"changed"
        );
    }

    #[test]
    fn copy_returns_the_truncated_collision_name_without_replacing_a_file() {
        let game = tempfile::tempdir().unwrap();
        let target = tempfile::tempdir().unwrap();
        let base = "a".repeat(250);
        let folder = format!("{base}界");
        fs::rename(save(game.path()), game.path().join("saves").join(&folder)).unwrap();
        let output = target.path().join("saves");
        fs::create_dir(&output).unwrap();
        fs::write(output.join(&folder), b"keep").unwrap();
        let name = copy(game.path(), &folder, target.path(), "copy").unwrap();
        assert_eq!(name, format!("{base} (2)"));
        assert_eq!(fs::read(output.join(folder)).unwrap(), b"keep");
        assert_eq!(
            fs::read(output.join(name).join("level.dat")).unwrap(),
            b"damaged"
        );
    }

    #[test]
    fn exclusive_move_cannot_replace_an_intervening_empty_directory() {
        let game = tempfile::tempdir().unwrap();
        let world = save(game.path());
        let destination = game.path().join("occupied");
        fs::create_dir(&destination).unwrap();
        assert!(move_new(&world, &destination).is_err());
        assert_eq!(fs::read_dir(destination).unwrap().count(), 0);
        assert!(world.join("level.dat").is_file());
    }

    #[test]
    fn refuses_incomplete_or_modified_staged_files() {
        let game = tempfile::tempdir().unwrap();
        let world = save(game.path());
        let output = game.path().join("backups");
        for remove in [true, false] {
            let staged = StagedWorld::new(&world, &output, None).unwrap();
            let region = staged.stage.path().join("world/region/r.0.0.mca");
            if remove {
                fs::remove_file(region).unwrap();
            } else {
                fs::write(region, b"truncated").unwrap();
            }
            assert!(staged.publish("Valley").is_err());
            assert_eq!(fs::read_dir(&output).unwrap().count(), 0);
        }
    }

    #[test]
    fn equal_length_corruption_on_either_side_fails_even_with_matching_stamps() {
        let game = tempfile::tempdir().unwrap();
        let world = save(game.path());
        let output = game.path().join("backups");
        let region = Path::new("region/r.0.0.mca");
        for source in [false, true] {
            let mut staged = StagedWorld::new(&world, &output, None).unwrap();
            let path = if source {
                world.join(region)
            } else {
                staged.stage.path().join("world").join(region)
            };
            fs::write(&path, b"tampered").unwrap();
            // Model a filesystem whose timestamps do not distinguish the writes.
            let stamp = Stamp::new(metadata(&path).unwrap()).unwrap();
            let entry = staged.snapshot.entries.get_mut(region).unwrap();
            if source {
                entry.source = stamp;
            } else {
                entry.copied = Some(stamp);
            }
            assert_eq!(staged.publish("Valley").unwrap_err().to_string(), CHANGED);
            assert_eq!(fs::read_dir(&output).unwrap().count(), 0);
            let expected = if source { b"tampered" } else { b"original" };
            assert_eq!(fs::read(world.join(region)).unwrap(), expected);
        }
    }

    #[test]
    fn moving_the_source_or_reparenting_the_stage_aborts_publication() {
        let game = tempfile::tempdir().unwrap();
        let world = save(game.path());
        let output = game.path().join("backups");
        let staged = StagedWorld::new(&world, &output, None).unwrap();
        let moved = game.path().join("moved");
        fs::rename(&world, &moved).unwrap();
        save(game.path());
        fs::write(world.join("level.dat"), b"replacement").unwrap();
        assert!(staged.publish("Valley").is_err());
        assert_eq!(fs::read(moved.join("level.dat")).unwrap(), b"damaged");
        assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"replacement");
        assert_eq!(fs::read_dir(&output).unwrap().count(), 0);

        let staged = StagedWorld::new(&world, &output, None).unwrap();
        let displaced = game.path().join("displaced");
        fs::rename(&output, &displaced).unwrap();
        fs::create_dir(&output).unwrap();
        let path = staged.stage.path();
        fs::rename(displaced.join(path.file_name().unwrap()), path).unwrap();
        assert!(staged.publish("Valley").is_err());
        assert!(!output.join("Valley").exists());
        assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"replacement");
    }

    #[test]
    fn cleanup_does_not_delete_a_world_moved_over_the_staged_payload() {
        let game = tempfile::tempdir().unwrap();
        let world = save(game.path());
        let output = game.path().join("backups");
        let staged = StagedWorld::new(&world, &output, None).unwrap();
        let payload = staged.stage.path().join("world");
        fs::rename(&payload, game.path().join("displaced")).unwrap();
        fs::rename(&world, &payload).unwrap();
        assert!(staged.publish("Valley").is_err());
        assert_eq!(
            fs::read(payload.join("region/r.0.0.mca")).unwrap(),
            b"original"
        );
        assert!(!output.join("Valley").exists());
    }

    #[test]
    fn trial_copy_skips_a_busy_destination_and_does_not_share_writes() {
        let game = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let world = save(game.path());
        let occupied = save(other.path());
        let guard = File::create_new(occupied.join("session.lock")).unwrap();
        guard.lock().unwrap();
        let folder = copy(game.path(), "Valley", other.path(), "copy").unwrap();
        assert_eq!(folder, "Valley (2)");
        let trial = other.path().join("saves").join(folder);
        fs::write(trial.join("level.dat"), b"upgraded").unwrap();
        assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"damaged");
        assert_eq!(fs::read(occupied.join("level.dat")).unwrap(), b"damaged");
        assert!(!world.join("session.lock").exists());
    }

    fn rejects_mutation(mutate: impl FnOnce(&Path)) {
        let game = tempfile::tempdir().unwrap();
        let world = save(game.path());
        let output = game.path().join("backups");
        let staged = StagedWorld::new(&world, &output, None).unwrap();
        mutate(&world);
        let err = staged.publish("Valley").unwrap_err();
        assert_eq!(err.to_string(), CHANGED);
        assert_eq!(fs::read_dir(output).unwrap().count(), 0);
    }

    #[test]
    fn rejects_changes_to_already_copied_files_and_directories() {
        rejects_mutation(|world| {
            let path = world.join("region/r.0.0.mca");
            fs::write(&path, b"modified").unwrap();
            File::options()
                .write(true)
                .open(path)
                .unwrap()
                .set_modified(UNIX_EPOCH)
                .unwrap();
        });
        rejects_mutation(|world| fs::remove_file(world.join("level.dat")).unwrap());
        rejects_mutation(|world| fs::create_dir(world.join("region/extra")).unwrap());
    }

    #[test]
    fn rejects_a_new_session_without_creating_a_lock_in_the_source() {
        rejects_mutation(|world| {
            File::create_new(world.join("session.lock")).unwrap();
        });
    }

    #[test]
    fn refuses_to_publish_under_a_replaced_session_lock() {
        let game = tempfile::tempdir().unwrap();
        let world = save(game.path());
        let output = game.path().join("backups");
        let lock = world.join("session.lock");
        fs::write(&lock, b"stale").unwrap();
        let guard = session(&lock).unwrap();
        let staged = StagedWorld::new(&world, &output, guard.as_ref()).unwrap();
        // POSIX record locks alone cannot be probed from the owning process.
        #[cfg(any(target_os = "linux", windows))]
        assert!(File::open(&lock).unwrap().try_lock().is_err());
        fs::rename(&lock, game.path().join("old.lock")).unwrap();
        fs::write(&lock, b"active").unwrap();
        let err = staged.publish("Valley").unwrap_err();
        assert_eq!(err.to_string(), CHANGED);
        assert_eq!(fs::read_dir(output).unwrap().count(), 0);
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
    fn rejects_linked_ancestors_and_preserves_replacements_during_cleanup() {
        use std::os::unix::fs::symlink;
        let game = tempfile::tempdir().unwrap();
        let game = game.path();
        let world = save(game);
        let outside = tempfile::tempdir().unwrap();
        let linked = game.join("linked");
        symlink(outside.path(), &linked).unwrap();
        fs::create_dir(outside.path().join("instance")).unwrap();
        assert!(copy(game, "Valley", &linked.join("instance"), "copy").is_err());
        assert!(!outside.path().join("instance/saves").exists());

        let output = game.join("backups");
        let staged = StagedWorld::new(&world, &output, None).unwrap();
        let replacement = outside
            .path()
            .join(staged.stage.path().file_name().unwrap());
        fs::rename(&output, game.join("displaced")).unwrap();
        symlink(outside.path(), &output).unwrap();
        fs::create_dir_all(replacement.join("world")).unwrap();
        fs::write(replacement.join("world/level.dat"), b"keep").unwrap();
        assert!(staged.publish("Valley").is_err());
        assert!(!outside.path().join("Valley").exists());
        assert_eq!(
            fs::read(replacement.join("world/level.dat")).unwrap(),
            b"keep"
        );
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
        fs::hard_link(world.join("level.dat"), game.join("linked.dat")).unwrap();
        assert!(copy(game, "Valley", game, "backup").is_err());
        assert_eq!(fs::read_dir(game.join("backups")).unwrap().count(), 0);
        fs::remove_file(game.join("linked.dat")).unwrap();
        let dangling = game.join("backups/Valley");
        symlink("missing", &dangling).unwrap();
        assert_eq!(copy(game, "Valley", game, "backup").unwrap(), "Valley (2)");
        assert_eq!(fs::read_link(&dangling).unwrap(), Path::new("missing"));
        fs::remove_file(dangling).unwrap();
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
