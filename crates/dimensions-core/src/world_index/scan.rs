use super::{Record, valid_instance};
use crate::{
    library::{Instance, Loader},
    preferences, worlds,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, Metadata},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) fn games(root: &Path) -> Result<PathBuf, String> {
    // load() can complete an interrupted relocation. The caller holds storage
    // shared; leave recovery to the owner of the move, never a library read.
    match preferences::checked_metadata(&root.join(".games-relocation.json")) {
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(e.to_string()),
        Ok(_) => return Err("Finish moving game files before indexing worlds".into()),
    }
    preferences::games_path_read_only(root).map_err(|e| e.to_string())
}

fn nanos(time: SystemTime) -> i128 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(delta) => delta.as_nanos() as i128,
        Err(e) => -(e.duration().as_nanos() as i128),
    }
}

#[cfg(unix)]
fn identity(_: &Path, meta: &Metadata) -> io::Result<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    Ok((meta.dev(), meta.ino()))
}

#[cfg(windows)]
fn identity(path: &Path, _: &Metadata) -> io::Result<(u64, u64)> {
    use std::{
        fs::File,
        os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
        FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle,
    };
    let file = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: The borrowed handle and output buffer outlive the synchronous call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 || info.nNumberOfLinks != 1 {
        return Err(io::Error::other("Unexpected world link"));
    }
    Ok((
        u64::from(info.dwVolumeSerialNumber),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}

#[cfg(not(any(unix, windows)))]
fn identity(_: &Path, _: &Metadata) -> io::Result<(u64, u64)> {
    Err(io::Error::other("Cannot identify world storage"))
}

// Java replaces level.dat during normal saves. Only the directory identifies
// the world; creation time also distinguishes recycled file numbers where available.
pub(crate) fn world_id(path: &Path) -> io::Result<String> {
    let meta = worlds::metadata(path)?;
    if !meta.is_dir() {
        return Err(io::Error::other("Not a world directory"));
    }
    let (device, file) = identity(path, &meta)?;
    let birth = meta.created().map(nanos).unwrap_or_default();
    Ok(format!("{device:x}-{file:x}-{birth:x}"))
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Stamp {
    identity: (u64, u64),
    len: u64,
    modified: i128,
    #[cfg(unix)]
    changed: (i64, i64),
    #[cfg(windows)]
    created: i128,
}

impl Stamp {
    pub(super) fn read(path: &Path, directory: bool) -> io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let meta = worlds::metadata(path)?;
        if meta.is_dir() != directory {
            return Err(io::Error::other("Unexpected world file type"));
        }
        Ok(Self {
            identity: identity(path, &meta)?,
            len: meta.len(),
            modified: nanos(meta.modified()?),
            #[cfg(unix)]
            changed: (meta.ctime(), meta.ctime_nsec()),
            #[cfg(windows)]
            created: nanos(meta.created()?),
        })
    }

    pub(super) fn seconds(&self) -> i64 {
        (self.modified.max(0) / 1_000_000_000) as i64
    }
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Level {
    pub stamp: Stamp,
    pub name: Option<String>,
}

struct Folders {
    stamp: Stamp,
    names: Vec<String>,
}

#[derive(Default)]
struct Cache {
    folders: HashMap<PathBuf, Folders>,
    levels: HashMap<String, Level>,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);

#[cfg(test)]
thread_local! {
    pub(super) static DECODES: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

impl Cache {
    fn folders(&mut self, path: &Path) -> io::Result<Folders> {
        let stamp = Stamp::read(path, true)?;
        if let Some(previous) = self.folders.remove(path)
            && previous.stamp == stamp
        {
            return Ok(previous);
        }
        let mut names = Vec::new();
        for item in fs::read_dir(path)? {
            if let Ok(name) = item?.file_name().into_string()
                && worlds::valid_folder(&name)
            {
                names.push(name);
            }
        }
        names.sort_unstable();
        Ok(Folders { stamp, names })
    }

    fn level(&mut self, id: &str, path: &Path, saved: Option<&Record>) -> io::Result<Level> {
        // Editing a file does not necessarily change either parent directory.
        let stamp = Stamp::read(path, false)?;
        if let Some(level) = self.levels.remove(id)
            && level.stamp == stamp
        {
            return Ok(level);
        }
        if let Some(record) = saved
            && record.level.stamp == stamp
        {
            return Ok(record.level.clone());
        }
        #[cfg(test)]
        DECODES.with(|n| n.set(n.get() + 1));
        let name = worlds::level_name(path);
        if stamp != Stamp::read(path, false)? {
            return Err(io::Error::other("World changed during indexing"));
        }
        Ok(Level { stamp, name })
    }
}

fn vanilla(game: &Path, row: &Instance) -> bool {
    if row.loader != Loader::Vanilla || !crate::manifest::supported_id(&row.version) {
        return false;
    }
    let mods = game.join("mods");
    match worlds::metadata(&mods) {
        Err(e) if e.kind() == ErrorKind::NotFound => true,
        Ok(meta) if meta.is_dir() => {
            fs::read_dir(mods).is_ok_and(|mut files| files.next().is_none())
        }
        _ => false,
    }
}

pub(super) struct Discovery {
    pub records: Vec<Record>,
    pub complete: HashSet<String>,
}

pub(super) fn discover(
    games: &Path,
    rows: &[Instance],
    saved: &BTreeMap<String, Record>,
) -> Discovery {
    // Only the last sweep is retained. Concurrent readers can do their I/O
    // independently; no filesystem calls run under the cache mutex.
    let mut previous = CACHE.lock().unwrap().take().unwrap_or_default();
    let mut next = Cache::default();
    let mut records = Vec::new();
    let mut complete = HashSet::new();
    for row in rows {
        if row.archived || row.legacy_player || !valid_instance(&row.id) {
            continue;
        }
        let game = games.join(&row.id);
        if !worlds::metadata(&game).is_ok_and(|meta| meta.is_dir())
            || crate::runtime::projection::ensure_settled(&game).is_err()
        {
            continue;
        }
        let saves = game.join("saves");
        let Ok(folders) = previous.folders(&saves) else {
            continue;
        };
        let mut clean = true;
        let mut independent = None;
        for folder in &folders.names {
            let path = saves.join(folder);
            let Ok(id) = world_id(&path) else {
                clean = false;
                continue;
            };
            if next.levels.contains_key(&id) {
                continue;
            }
            let old = saved.get(&id);
            let level = match previous.level(&id, &path.join("level.dat"), old) {
                Ok(level) => level,
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    // Minecraft rotates level.dat during a save. A missing file
                    // is not evidence that the known directory was removed.
                    if old.is_some() {
                        clean = false;
                    }
                    continue;
                }
                Err(_) => {
                    clean = false;
                    continue;
                }
            };
            let icon = path.join("icon.png");
            let icon = worlds::metadata(&icon)
                .ok()
                .filter(Metadata::is_file)
                .and_then(|_| icon.into_os_string().into_string().ok());
            next.levels.insert(id.clone(), level.clone());
            let configured = old.is_some_and(|r| r.configured);
            records.push(Record {
                id,
                instance_id: row.id.clone(),
                folder: folder.clone(),
                level,
                icon,
                configured,
                independent: old.filter(|r| r.configured).map_or_else(
                    || *independent.get_or_insert_with(|| vanilla(&game, row)),
                    |r| r.independent,
                ),
                default_instance: old
                    .filter(|r| r.independent || r.instance_id == row.id)
                    .and_then(|r| r.default_instance.clone()),
                last_instance: old.and_then(|r| r.last_instance.clone()),
            });
        }
        if clean {
            complete.insert(row.id.clone());
        }
        next.folders.insert(saves, folders);
    }
    *CACHE.lock().unwrap() = Some(next);
    Discovery { records, complete }
}
