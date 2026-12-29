use crate::{
    library::{self, Instance, Loader},
    manifest, runtime,
};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata},
    hash::{DefaultHasher, Hash, Hasher},
    io::{self, ErrorKind, Read},
    path::{Path, PathBuf},
    time::SystemTime,
};
use tempfile::{Builder, TempDir, TempPath};

const CHANGED: &str = "The source changed. Review the instance again before copying.";

#[derive(Debug)]
pub struct Review {
    pub fingerprint: String,
    pub name: String,
    pub version: String,
    pub fabric: bool,
    pub files: u32,
    pub bytes: u64,
    pub loader: String,
}

mod local;
mod mmc;
mod modrinth;
mod official;
mod sources;
use sources::{Candidate, read_metadata, safe_component};
pub use sources::{
    Profile, import, import_selected, inspect, inspect_profile, profiles, validate_destination,
};
#[cfg(test)]
use {mmc::components, sources::import_with};

fn instance_name(cfg: &str) -> io::Result<String> {
    let mut general = true;
    for line in cfg.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('[') {
            general = line == "[General]";
        } else if general
            && let Some((key, value)) = line.split_once('=')
            && key.trim() == "name"
            && !value.trim().is_empty()
        {
            return Ok(value.trim().to_owned());
        }
    }
    Err(io::Error::other("Missing instance name in instance.cfg"))
}

// Derived Serde structs also accept positional arrays. Launcher descriptors
// require actual JSON objects so an unrelated format cannot be misidentified.
struct Object<T>(T);

impl<'de, T: Deserialize<'de>> Deserialize<'de> for Object<T> {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        use serde::de::{MapAccess, Visitor, value::MapAccessDeserializer};
        use std::marker::PhantomData;

        struct Map<T>(PhantomData<T>);
        impl<'de, T: Deserialize<'de>> Visitor<'de> for Map<T> {
            type Value = Object<T>;

            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON object")
            }

            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(Object)
            }
        }
        d.deserialize_map(Map(PhantomData))
    }
}

#[derive(PartialEq, Eq, Hash)]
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
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
            return Err(io::Error::other("Unexpected reparse point in instance"));
        }
        if !meta.is_dir() && !meta.is_file() {
            return Err(io::Error::other(
                "Unexpected link or special file in instance",
            ));
        }
        #[cfg(unix)]
        if meta.is_file() && meta.nlink() != 1 {
            return Err(io::Error::other("Unexpected hard link in instance"));
        }
        Ok(Self {
            directory: meta.is_dir(),
            len: meta.len(),
            modified: meta.modified()?,
            #[cfg(windows)]
            created: meta.created()?,
            #[cfg(unix)]
            // NSOpenPanel can update folder attributes after selection. Track
            // directory identity and mtime, but reserve ctime for file changes.
            identity: if meta.is_dir() {
                (meta.dev(), meta.ino(), 0, 0)
            } else {
                (meta.dev(), meta.ino(), meta.ctime(), meta.ctime_nsec())
            },
        })
    }

    fn read(path: &Path) -> io::Result<Self> {
        Self::new(path.symlink_metadata()?)
            .map_err(|e| io::Error::other(format!("{}: {e}", path.display())))
    }

    fn directory(path: &Path) -> io::Result<Self> {
        let stamp = Self::read(path)?;
        if !stamp.directory {
            return Err(io::Error::other(format!(
                "Not a directory: {}",
                path.display()
            )));
        }
        Ok(stamp)
    }

    fn verify(&self, path: &Path) -> io::Result<()> {
        if *self != Self::read(path)? {
            return Err(io::Error::other(CHANGED));
        }
        Ok(())
    }

    fn open(&self, path: &Path) -> io::Result<impl Read> {
        self.verify(path)?;
        let file = File::open(path)?;
        if self.directory || *self != Self::new(file.metadata()?)? {
            return Err(io::Error::other(CHANGED));
        }
        #[cfg(windows)]
        {
            use std::os::windows::io::AsRawHandle;
            use windows_sys::Win32::Storage::FileSystem::{
                BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
            };
            let mut info = BY_HANDLE_FILE_INFORMATION::default();
            // SAFETY: the open file and output buffer outlive this synchronous query.
            if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
                return Err(io::Error::last_os_error());
            }
            if info.nNumberOfLinks != 1 {
                return Err(io::Error::other("Unexpected hard link in instance"));
            }
        }
        Ok(file.take(self.len.saturating_add(1)))
    }

    fn copy(&self, path: &Path, mut out: &File) -> io::Result<()> {
        if io::copy(&mut self.open(path)?, &mut out)? != self.len {
            return Err(io::Error::other(CHANGED));
        }
        Ok(())
    }

    fn digest(&self, path: &Path) -> io::Result<[u8; 32]> {
        let mut hash = Sha256::new();
        if io::copy(&mut self.open(path)?, &mut hash)? != self.len {
            return Err(io::Error::other(CHANGED));
        }
        Ok(hash.finalize().into())
    }
}

fn descriptor(path: &Path) -> io::Result<(String, Stamp)> {
    metadata_text(path, 1024 * 1024)
}

fn metadata_text(path: &Path, limit: u64) -> io::Result<(String, Stamp)> {
    let stamp = Stamp::read(path)?;
    if stamp.directory || stamp.len > limit {
        return Err(io::Error::other(format!(
            "Invalid instance file: {}",
            path.display()
        )));
    }
    let mut text = String::with_capacity(stamp.len as usize);
    if stamp.open(path)?.read_to_string(&mut text)? as u64 != stamp.len {
        return Err(io::Error::other(CHANGED));
    }
    Ok((text, stamp))
}

#[derive(Clone, Copy)]
enum Contents {
    Instance,
    Inputs,
    Archive,
    Worlds,
    Verbatim,
}

impl Contents {
    // The game directory also serves as Java's home. Only seed game inputs;
    // player data goes into full copies and discard archives, never templates or test clients.
    fn root(self, name: &str) -> Option<Self> {
        match name {
            "saves" | "backups" if !matches!(self, Self::Inputs) => Some(Self::Worlds),
            "screenshots" | "servers.dat" | "servers.dat_old" | "hotbar.nbt" | "schematics"
            | "journeymap" | "xaerowaypoints" | "xaeroworldmap" | "replay_recordings" => {
                (!matches!(self, Self::Inputs)).then_some(self)
            }
            "launcher.log" | "logs" | "crash-reports" => {
                matches!(self, Self::Archive).then_some(self)
            }
            "mods" | "config" | "defaultconfigs" | "resourcepacks" | "shaderpacks"
            | "datapacks" | "texturepacks" | "assets" | "kubejs" | "scripts" | "options.txt"
            | "optionsof.txt" | "optionsshaders.txt" => {
                (!matches!(self, Self::Archive)).then_some(self)
            }
            _ => None,
        }
    }

    fn excluded(self, name: &str) -> bool {
        let stem = name.trim_start_matches('.').split('.').next().unwrap();
        if matches!(self, Self::Inputs)
            && (matches!(
                stem,
                "servers"
                    | "saves"
                    | "backups"
                    | "world"
                    | "worlds"
                    | "playerdata"
                    | "screenshots"
                    | "hotbar"
                    | "schematics"
                    | "journeymap"
                    | "xaerowaypoints"
                    | "xaeroworldmap"
                    | "waypoints"
                    | "replay_recordings"
                    | "runtime"
                    | "libraries"
                    | "development"
            ) || matches!(name.rsplit_once('.'), Some((_, "mca" | "mcr" | "mcc"))))
        {
            return true;
        }
        matches!(
            stem,
            "crash-reports" | "server-resource-packs" | "profilekeys" | "authme" | "ias" | "reauth"
        ) || matches!(name, ".minecraft" | ".ds_store")
            || stem.starts_with("launcher_profiles")
            || name.contains("account")
            || name.contains("credential")
            || name.contains("token")
            || name.contains("cache")
            || name.ends_with(".lock")
            || name.split('.').any(|part| part == "log")
            || name.split(['.', '-', '_', ' ']).any(|part| {
                matches!(
                    part,
                    "logs"
                        | "tmp"
                        | "temp"
                        | "downloads"
                        | "auth"
                        | "oauth"
                        | "reauth"
                        | "authme"
                        | "ias"
                        | "authlib"
                        | "microsoftauth"
                        | "session"
                        | "sessions"
                )
            })
    }
}

pub(crate) fn world_marker(name: &std::ffi::OsStr) -> bool {
    name.eq_ignore_ascii_case("level.dat") || name.eq_ignore_ascii_case("level.dat_old")
}

// A mod may save a private world anywhere, including in otherwise ignored data.
pub(crate) fn preserve_unknown_world(path: &Path, depth: usize) -> io::Result<()> {
    if depth > 64 {
        return Err(io::Error::other(
            "Instance directory nesting exceeds 64 levels",
        ));
    }
    if path.file_name().is_some_and(world_marker) {
        return Err(io::Error::other(format!(
            "Move the world at {} to a safe location before discarding this player",
            path.display()
        )));
    }
    let stamp = Stamp::read(path)?;
    if stamp.directory {
        for entry in fs::read_dir(path)? {
            preserve_unknown_world(&entry?.path(), depth + 1)?;
        }
        stamp.verify(path)?;
    }
    Ok(())
}

#[derive(Default, Hash)]
struct Tree {
    entries: Vec<(PathBuf, Stamp)>,
    files: u32,
    bytes: u64,
}

impl Tree {
    fn scan(game: &Path, contents: Contents) -> io::Result<Self> {
        let mut tree = Self::default();
        tree.visit(game.to_owned(), 0, contents)?;
        // Stable review identity and parents before children regardless of read_dir order.
        tree.entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        Ok(tree)
    }

    fn visit(&mut self, path: PathBuf, depth: usize, contents: Contents) -> io::Result<()> {
        if depth > 64 {
            return Err(io::Error::other(
                "Instance directory nesting exceeds 64 levels",
            ));
        }
        let stamp = Stamp::read(&path)?;
        if stamp.directory {
            let assets = path
                .file_name()
                .is_some_and(|n| n.eq_ignore_ascii_case("assets"));
            let mods = depth == 1
                && path
                    .file_name()
                    .is_some_and(|n| n.eq_ignore_ascii_case("mods"));
            let mut pending = Vec::new();
            for entry in fs::read_dir(&path)? {
                let entry = entry?;
                if matches!(contents, Contents::Verbatim)
                    || depth > 0 && matches!(contents, Contents::Archive | Contents::Worlds)
                {
                    // World data is opaque, including mod-specific files named like caches.
                    if matches!(contents, Contents::Worlds)
                        && depth == 2
                        && entry.file_name().eq_ignore_ascii_case("session.lock")
                        && entry.file_type()?.is_file()
                    {
                        continue;
                    }
                    self.visit(entry.path(), depth + 1, contents)?;
                    continue;
                }
                let mut name = entry.file_name();
                name.make_ascii_lowercase();
                let name = name
                    .to_str()
                    .ok_or_else(|| io::Error::other("Invalid instance filename"))?;
                if depth == 0 {
                    if let Some(child) = contents.root(name) {
                        self.visit(entry.path(), depth + 1, child)?;
                    } else if matches!(contents, Contents::Archive) {
                        preserve_unknown_world(&entry.path(), 1)?;
                    }
                    continue;
                }
                let mod_file = mods
                    && (name.ends_with(".jar") || name.ends_with(".jar.disabled"))
                    && entry.file_type()?.is_file();
                if (!mod_file && contents.excluded(name))
                    || (assets
                        && matches!(
                            name,
                            "objects" | "indexes" | "virtual" | "log_configs" | "skins"
                        ))
                {
                    continue;
                }
                if matches!(contents, Contents::Inputs) {
                    // A mod's world can have any folder name. Don't visit siblings
                    // until we know there's no level.dat in this directory.
                    if world_marker(name.as_ref()) {
                        return Ok(());
                    }
                    pending.push(entry);
                } else {
                    self.visit(entry.path(), depth + 1, contents)?;
                }
            }
            for entry in pending {
                self.visit(entry.path(), depth + 1, contents)?;
            }
        } else {
            self.files = self
                .files
                .checked_add(1)
                .ok_or_else(|| io::Error::other("Too many files"))?;
            self.bytes = self
                .bytes
                .checked_add(stamp.len)
                .ok_or_else(|| io::Error::other("Instance too large"))?;
        }
        self.entries.push((path, stamp));
        Ok(())
    }

    fn copy(&self, game: &Path, destination: &Path, discard: bool) -> io::Result<Vec<File>> {
        let mut world_locks = Vec::new();
        for (path, stamp) in &self.entries {
            let relative = path.strip_prefix(game).map_err(io::Error::other)?;
            if stamp.directory {
                stamp.verify(path)?;
                if relative
                    .parent()
                    .is_some_and(|p| p.as_os_str().eq_ignore_ascii_case("saves"))
                {
                    world_locks.push(if discard {
                        runtime::world_lease::write(path)?
                    } else {
                        runtime::world_lease::read(path)?
                    });
                    if let Some(lock) = crate::worlds::lock_session(&path.join("session.lock"))? {
                        world_locks.push(lock);
                    }
                }
                if !relative.as_os_str().is_empty() {
                    fs::create_dir(destination.join(relative))?;
                }
            } else {
                let output = File::create_new(destination.join(relative))?;
                stamp.copy(path, &output)?;
                if discard {
                    output.sync_all()?;
                }
            }
        }
        Ok(world_locks)
    }

    // Scan the destination without source exclusions: even an extra empty folder
    // or session.lock means this is not the archive we just wrote.
    fn verify_archive(&self, game: &Path, archive: &Path) -> io::Result<Self> {
        let copied = Self::scan(archive, Contents::Verbatim)?;
        if copied.entries.len() != self.entries.len() {
            return Err(io::Error::other(CHANGED));
        }
        for ((path, stamp), (to, output)) in self.entries.iter().zip(&copied.entries).rev() {
            if path.strip_prefix(game).unwrap() != to.strip_prefix(archive).unwrap()
                || stamp.directory != output.directory
            {
                return Err(io::Error::other(CHANGED));
            }
            if stamp.directory {
                sync_directory(to)?;
            } else if stamp.len != output.len || stamp.digest(path)? != output.digest(to)? {
                return Err(io::Error::other(format!(
                    "Archive verification failed: {}",
                    to.display()
                )));
            }
        }
        copied.verify()?;
        Ok(copied)
    }

    fn verify_moved(&self, from: &Path, to: &Path, contents: Contents) -> io::Result<()> {
        let moved = Self::scan(to, contents)?;
        if self.entries.len() != moved.entries.len()
            || self
                .entries
                .iter()
                .zip(&moved.entries)
                .any(|((a, before), (b, after))| {
                    before != after || a.strip_prefix(from).unwrap() != b.strip_prefix(to).unwrap()
                })
        {
            return Err(io::Error::other(CHANGED));
        }
        moved.verify()
    }

    fn verify(&self) -> io::Result<()> {
        // Recheck earlier files too; the directory stamps catch additions and removals.
        for (path, stamp) in &self.entries {
            stamp.verify(path)?;
        }
        Ok(())
    }
}

fn message(error: io::Error) -> String {
    error.to_string()
}

fn source_path(path: &Path) -> io::Result<PathBuf> {
    crate::preferences::checked_metadata(path)?;
    Stamp::directory(path)?;
    path.canonicalize()
}

// Check the nearest existing parent before creating even a missing data root.
fn separate(source: &Path, target: &Path) -> io::Result<()> {
    let target = std::path::absolute(target)?;
    for parent in target.ancestors() {
        match parent.canonicalize() {
            Ok(path) => {
                if path.starts_with(source) || (parent == target && source.starts_with(path)) {
                    return Err(io::Error::other("Source and destination must be separate"));
                }
                return Ok(());
            }
            Err(e) if e.kind() == ErrorKind::NotFound && parent.file_name().is_some() => (),
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("Invalid destination directory"))
}

fn directory(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    Stamp::directory(path)?;
    Ok(())
}

fn optional(path: &Path) -> io::Result<Option<Stamp>> {
    match Stamp::read(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        result => result.map(Some),
    }
}

fn cover(root: &Path, id: &str) -> io::Result<Option<(PathBuf, Stamp)>> {
    let covers = root.join("covers");
    if optional(&covers)?.is_none() {
        return Ok(None);
    }
    Stamp::directory(&covers)?;
    let path = covers.join(id);
    let Some(stamp) = optional(&path)? else {
        return Ok(None);
    };
    if stamp.directory || stamp.len > 32 * 1024 * 1024 {
        return Err(io::Error::other("Invalid custom cover"));
    }
    Ok(Some((path, stamp)))
}

pub(crate) struct GameGuard {
    game: PathBuf,
    lock: Option<File>,
}

impl GameGuard {
    fn stamp(game: &Path) -> io::Result<Option<Stamp>> {
        let Some(dir) = optional(game)? else {
            return Ok(None);
        };
        if !dir.directory {
            return Err(io::Error::other("Invalid game directory"));
        }
        match optional(&game.join("runtime.lock"))? {
            Some(stamp) if stamp.directory => Err(io::Error::other("Invalid game lock")),
            stamp => Ok(stamp),
        }
    }

    pub(crate) fn existing(_root: &Path, games: &Path, id: &str) -> Result<Self, String> {
        let game = games.join(id);
        let lock = if Self::stamp(&game).map_err(message)?.is_some() {
            // Windows also checks the lease inherited by an orphaned JVM.
            #[cfg(windows)]
            let file = runtime::instance_lock(_root, id)?;
            #[cfg(not(windows))]
            let file = {
                let file = File::open(game.join("runtime.lock")).map_err(message)?;
                file.try_lock()
                    .map_err(|_| "A game or installation is already active")?;
                file
            };
            Some(file)
        } else {
            None
        };
        Ok(Self { game, lock })
    }

    pub(crate) fn verify(&self) -> io::Result<()> {
        let held = self
            .lock
            .as_ref()
            .map(|f| Stamp::new(f.metadata()?))
            .transpose()?;
        if Self::stamp(&self.game)? != held {
            return Err(io::Error::other("Game lock changed during the edit"));
        }
        Ok(())
    }
}

fn locked_game(root: &Path, id: &str) -> Result<(PathBuf, File), String> {
    Stamp::directory(root).map_err(message)?;
    runtime::instance(root, id)?;
    let game = runtime::game_dir(root, id)?;
    Stamp::directory(&game).map_err(message)?;
    optional(&game.join("runtime.lock")).map_err(message)?;
    let lock = runtime::instance_lock(root, id)?;
    if game != runtime::games_root(root)?.join(id)
        || root
            .canonicalize()
            .map_err(message)?
            .starts_with(game.canonicalize().map_err(message)?)
    {
        return Err("Invalid source game directory".into());
    }
    Ok((game, lock))
}

pub fn duplicate(root: &Path, id: &str, name: String) -> Result<Instance, String> {
    duplicate_as(root, id, name, None)
}

pub fn duplicate_as(
    root: &Path,
    id: &str,
    name: String,
    target: Option<(String, Loader)>,
) -> Result<Instance, String> {
    let (game, _lock) = locked_game(root, id)?;
    let original = runtime::instance(root, id)?;
    if let Some((version, loader)) = &target {
        if development(root, &original)?.is_some() {
            return Err("Choose a non-development instance".into());
        }
        crate::prepare_instance(&root.join("runtime"), version, loader)?;
    }
    copy_instance(root, &game, original, name, target, Contents::Instance)
}

pub fn from_template(root: &Path, id: &str, name: String) -> Result<Instance, String> {
    let original = runtime::instance(root, id)?;
    if !original.template || development(root, &original)?.is_some() {
        return Err("Select an active, non-development template".into());
    }
    let (game, _lock) = locked_game(root, id)?;
    copy_instance(root, &game, original, name, None, Contents::Inputs)
}

fn copy_instance(
    root: &Path,
    game: &Path,
    original: Instance,
    name: String,
    target: Option<(String, Loader)>,
    contents: Contents,
) -> Result<Instance, String> {
    let id = &original.id;
    let (version, loader) =
        target.unwrap_or_else(|| (original.version.clone(), original.loader.clone()));
    let java = if manifest::java_major(&version) == manifest::java_major(&original.version) {
        original.java.clone()
    } else {
        library::JavaSettings::default()
    };
    let tree = Tree::scan(game, contents).map_err(message)?;
    let image = cover(root, id).map_err(message)?;
    publish(
        root,
        game.parent().unwrap(),
        game,
        &tree,
        image.as_ref(),
        |stage| {
            library::create_record(
                stage,
                library::Creation::new(name, original.icon.clone(), None)?,
                version,
                loader,
                original.memory_mb,
                (java, original.launch),
                false,
            )
        },
        || {
            if cover(root, id)? != image
                || runtime::instance(root, id).map_err(io::Error::other)? != original
                || (matches!(contents, Contents::Inputs)
                    && development(root, &original)
                        .map_err(io::Error::other)?
                        .is_some())
            {
                return Err(io::Error::other(CHANGED));
            }
            Ok(())
        },
    )
}

#[derive(Serialize, Deserialize)]
struct Development<'a> {
    id: &'a str,
    player: &'a str,
    // An explicit null means menu. A truncated marker must never authorize discard.
    #[serde(deserialize_with = "Deserialize::deserialize", borrow)]
    server: Option<&'a str>,
}

fn local_server(server: &str) -> bool {
    let Some((host, port)) = server.rsplit_once(':') else {
        return false;
    };
    matches!(host, "localhost" | "127.0.0.1" | "[::1]")
        && port.len() <= 5
        && port.bytes().all(|b| b.is_ascii_digit())
        && port.parse::<u16>().is_ok_and(|n| n != 0)
}

pub fn development(
    root: &Path,
    row: &Instance,
) -> Result<Option<(String, Option<String>)>, String> {
    let id = &row.id;
    let invalid = || format!("Missing or invalid development marker for {id}");
    if id.len() != 36 || uuid::Uuid::try_parse(id).is_err() {
        return Err(invalid());
    }
    let path = root.join("development").join(format!("{id}.json"));
    match crate::preferences::checked_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound && !row.development => return Ok(None),
        Ok(meta) if meta.is_file() => (),
        _ => return Err(invalid()),
    }
    let (json, _) = descriptor(&path).map_err(message)?;
    let marker: Development = serde_json::from_str(&json).map_err(|_| invalid())?;
    if marker.id != id
        || marker.player != row.name
        || marker.server.is_some_and(|server| !local_server(server))
        || !(3..=16).contains(&marker.player.len())
        || !marker
            .player
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return Err(invalid());
    }
    Ok(Some((
        marker.player.to_owned(),
        marker.server.map(str::to_owned),
    )))
}

pub fn develop(
    root: &Path,
    id: &str,
    count: u32,
    memory: u32,
    server: Option<&str>,
) -> Result<Vec<Instance>, String> {
    if !(2..=4).contains(&count) {
        return Err("Choose 2–4 development players".into());
    }
    if server.is_some_and(|server| !local_server(server)) {
        return Err("Enter a loopback server with a port, such as localhost:25565".into());
    }
    let (source, _lock) = locked_game(root, id)?;
    let original = runtime::instance(root, id)?;
    let games = source.parent().unwrap();
    let dir = root.join("development");
    separate(games, &dir).map_err(message)?;
    directory(&dir).map_err(message)?;
    let tree = Tree::scan(&source, Contents::Inputs).map_err(message)?;
    let instances = root.join("instances");
    let stage = tempfile::tempdir_in(&instances).map_err(message)?;
    let mut rows = Vec::with_capacity(count as usize);
    let mut guards = Vec::with_capacity(count as usize);
    for slot in 1..=count {
        let player = format!("Dev{slot}{:012x}", rand::random::<u64>() >> 16);
        let row = library::create_record(
            stage.path(),
            library::Creation::new(player, original.icon.clone(), None)?,
            original.version.clone(),
            original.loader.clone(),
            memory,
            (
                original.java.clone(),
                library::LaunchSettings {
                    min_memory_mb: original.launch.min_memory_mb.min(memory),
                    ..original.launch
                },
            ),
            true,
        )?;
        let game = stage_game(games, &row.id, &source, &tree).map_err(message)?;
        let lock = runtime::lock(game.path())?;
        let marker = Builder::new()
            .prefix(&row.id)
            .suffix(".json")
            .rand_bytes(0)
            .tempfile_in(&dir)
            .map_err(message)?;
        serde_json::to_writer(
            marker.as_file(),
            &Development {
                id: &row.id,
                player: &row.name,
                server,
            },
        )
        .map_err(|e| e.to_string())?;
        marker.as_file().sync_all().map_err(message)?;
        guards.push((lock, game, marker.into_temp_path()));
        rows.push(row);
    }
    tree.verify().map_err(message)?;
    if runtime::instance(root, id)? != original || runtime::games_root(root)? != games {
        return Err(CHANGED.into());
    }
    // Publish last, with every player locked until the entire batch commits.
    publish_records(stage.path(), &instances, &rows)?;
    for (_lock, game, mut marker) in guards {
        let _ = game.keep();
        marker.disable_cleanup(true);
    }
    Ok(rows)
}

pub fn discard(root: &Path, id: &str) -> Result<(), String> {
    Discard::stage(root, id)?.commit()
}

// TempDir otherwise removes whatever happens to be at its path on failure.
struct StagedArchive {
    dir: TempDir,
    original: Stamp,
}

impl StagedArchive {
    fn new(parent: &Path) -> io::Result<Self> {
        let dir = tempfile::tempdir_in(parent)?;
        let original = Stamp::directory(dir.path())?;
        Ok(Self { dir, original })
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn owns_directory(&self) -> bool {
        let Ok(current) = Stamp::directory(self.path()) else {
            return false;
        };
        #[cfg(unix)]
        return self.original.identity == current.identity;
        #[cfg(windows)]
        return self.original.created == current.created;
        #[cfg(not(any(unix, windows)))]
        false
    }
}

impl Drop for StagedArchive {
    fn drop(&mut self) {
        if !self.owns_directory() {
            self.dir.disable_cleanup(true);
        }
    }
}

struct Discard<'a> {
    root: &'a Path,
    row: Instance,
    identity: (String, Option<String>),
    guard: GameGuard,
    data: Tree,
    archive: Option<StagedArchive>,
    _worlds: Vec<File>,
}

impl<'a> Discard<'a> {
    fn stage(root: &'a Path, id: &str) -> Result<Self, String> {
        let (game, lock) = locked_game(root, id)?;
        let row = library::removal_instance(&root.join("instances"), id)?;
        let identity = development(root, &row)?.ok_or("Not a development instance")?;
        // A marker matching an ordinary offline name must not authorize deletion.
        if row.archived
            || !matches!(
                row.name.as_bytes(),
                [b'D', b'e', b'v', b'1'..=b'4', suffix @ ..]
                    if suffix.len() == 12 && suffix.iter().all(u8::is_ascii_hexdigit)
            )
        {
            return Err("Development player does not match instance".into());
        }
        let dir = root.join("development");
        separate(game.parent().unwrap(), &dir).map_err(message)?;
        let data = Tree::scan(&game, Contents::Archive).map_err(message)?;
        let (archive, worlds) = if data.entries.len() > 1 {
            let stage = StagedArchive::new(&dir).map_err(message)?;
            let worlds = data.copy(&game, stage.path(), true).map_err(message)?;
            (Some(stage), worlds)
        } else {
            (None, Vec::new())
        };
        Ok(Self {
            root,
            row,
            identity,
            guard: GameGuard {
                game,
                lock: Some(lock),
            },
            data,
            archive,
            _worlds: worlds,
        })
    }

    fn commit(self) -> Result<(), String> {
        let game = &self.guard.game;
        let id = &self.row.id;
        let dir = self.root.join("development");
        let instances = self.root.join("instances");
        let archive = dir.join(id);
        let hidden = game.with_file_name(format!(".discarded-{id}"));
        let mut moves = Vec::with_capacity(4);
        let verified = if let Some(stage) = &self.archive {
            if !stage.owns_directory() {
                return Err(CHANGED.into());
            }
            let copy = self
                .data
                .verify_archive(game, stage.path())
                .map_err(message)?;
            moves.push((stage.path().to_owned(), archive.clone()));
            Some(copy)
        } else {
            None
        };
        self.data.verify().map_err(message)?;
        let _library = library::lock(&instances).map_err(message)?;
        self.guard.verify().map_err(message)?;
        if development(self.root, &self.row)? != Some(self.identity)
            || runtime::games_root(self.root)?.join(id) != *game
            || library::removal_instance(&instances, id)? != self.row
        {
            return Err(CHANGED.into());
        }
        // Each rename stays on its own volume. Publish the archive first, hide the
        // record before the game, and keep all three originals even after success.
        let filename = format!("{id}.json");
        let held = format!(".discarded-{filename}");
        moves.push((instances.join(&filename), instances.join(&held)));
        moves.push((game.clone(), hidden.clone()));
        moves.push((dir.join(filename), dir.join(held)));
        quarantine(&moves, || {
            if optional(game)?.is_some() {
                return Err(io::Error::other(CHANGED));
            }
            self.data.verify_moved(game, &hidden, Contents::Archive)?;
            if let (Some(copy), Some(stage)) = (&verified, &self.archive) {
                copy.verify_moved(stage.path(), &archive, Contents::Verbatim)?;
            }
            Ok(())
        })
        .map_err(message)
    }
}

fn quarantine(
    moves: &[(PathBuf, PathBuf)],
    verify: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let mut moved = 0;
    let result = (|| {
        for (from, to) in moves {
            move_new(from, to)?;
            moved += 1;
            sync_directory(to.parent().unwrap())?;
        }
        verify()
    })();
    if let Err(error) = result {
        for (from, to) in moves[..moved].iter().rev() {
            // Never republish the record if its game could not be put back.
            if let Err(rollback) =
                move_new(to, from).and_then(|()| sync_directory(from.parent().unwrap()))
            {
                return Err(io::Error::other(format!(
                    "{error}; rollback failed: {rollback}. Recover from {}",
                    to.display()
                )));
            }
        }
        return Err(error);
    }
    Ok(())
}

fn sync_directory(_path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(_path)?.sync_all()?;
    Ok(())
}

// Neither quarantine nor rollback may replace a racing file or empty directory.
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let from = CString::new(from.as_os_str().as_bytes())?;
        let to = CString::new(to.as_os_str().as_bytes())?;
        // SAFETY: Both C strings live through the synchronous rename.
        #[cfg(target_os = "macos")]
        let result = unsafe { libc::renamex_np(from.as_ptr(), to.as_ptr(), libc::RENAME_EXCL) };
        #[cfg(target_os = "linux")]
        let result = unsafe {
            libc::renameat2(
                libc::AT_FDCWD,
                from.as_ptr(),
                libc::AT_FDCWD,
                to.as_ptr(),
                libc::RENAME_NOREPLACE,
            )
        };
        if result == 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        use windows_sys::Win32::Storage::FileSystem::{MOVEFILE_WRITE_THROUGH, MoveFileExW};
        let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
        let from = wide(from);
        let to = wide(to);
        // SAFETY: Both paths are NUL-terminated. No replace or cross-volume flags.
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), MOVEFILE_WRITE_THROUGH) } != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    Err(io::Error::other("Exclusive folder moves are not supported"))
}

fn stage_game(games: &Path, id: &str, source: &Path, tree: &Tree) -> io::Result<TempDir> {
    // Reserve the exact UUID exclusively on the destination volume.
    let game = Builder::new().prefix(id).rand_bytes(0).tempdir_in(games)?;
    tree.copy(source, game.path(), false)?;
    Ok(game)
}

fn publish_records(stage: &Path, instances: &Path, rows: &[Instance]) -> Result<(), String> {
    // On failure unpublish earlier rows before their game and marker guards drop.
    let mut rollback = Vec::with_capacity(rows.len().saturating_sub(1));
    for (index, row) in rows.iter().enumerate() {
        let filename = format!("{}.json", row.id);
        let path = instances.join(&filename);
        TempPath::try_from_path(stage.join(filename))
            .map_err(message)?
            .persist_noclobber(&path)
            .map_err(|e| e.error.to_string())?;
        if index + 1 < rows.len() {
            rollback.push(TempPath::try_from_path(path).map_err(message)?);
        }
    }
    for mut record in rollback {
        record.disable_cleanup(true);
    }
    Ok(())
}

fn publish(
    root: &Path,
    games: &Path,
    source: &Path,
    tree: &Tree,
    image: Option<&(PathBuf, Stamp)>,
    create: impl FnOnce(&Path) -> Result<Instance, String>,
    verify: impl FnOnce() -> io::Result<()>,
) -> Result<Instance, String> {
    let instances = root.join("instances");
    directory(&instances).map_err(message)?;
    Stamp::directory(games).map_err(message)?;
    let stage = tempfile::tempdir_in(&instances).map_err(message)?;
    let instance = create(stage.path())?;
    let game = stage_game(games, &instance.id, source, tree).map_err(message)?;
    let mut copied_cover = None;
    if let Some((path, stamp)) = image {
        let file = Builder::new()
            .prefix(&instance.id)
            .rand_bytes(0)
            .tempfile_in(root.join("covers"))
            .map_err(message)?;
        let (output, guard) = file.into_parts();
        stamp.copy(path, &output).map_err(message)?;
        copied_cover = Some(guard);
    }
    tree.verify().map_err(message)?;
    verify().map_err(message)?;
    if runtime::games_root(root)? != games {
        return Err("Game directory changed during copy".into());
    }
    publish_records(stage.path(), &instances, std::slice::from_ref(&instance))?;
    let _ = game.keep();
    if let Some(mut guard) = copied_cover {
        guard.disable_cleanup(true);
    }
    Ok(instance)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn source(root: &Path) -> Instance {
        library::create(
            &root.join("instances"),
            "Base".into(),
            "26.3".into(),
            crate::library::Loader::Fabric("0.20.1".into()),
        )
        .unwrap()
    }

    fn write_files(game: &Path, paths: &[&str]) {
        for path in paths {
            let file = game.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, path).unwrap();
        }
    }

    #[test]
    fn full_copy_preserves_player_data_without_sharing_mutable_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().canonicalize().unwrap();
        let original = source(root);
        let game = runtime::game_dir(root, &original.id).unwrap();
        let included = [
            "saves/session.lock/level.dat",
            "saves/Valley/data/session.lock",
            "backups/Valley/cache/map.dat",
            "backups/Valley.zip",
            "screenshots/Photo.png",
            "servers.dat",
            "hotbar.nbt",
            "XaeroWaypoints/Valley/waypoints.txt",
            "mods/Example.jar.disabled",
            "options.txt",
            "config/logging.toml",
            "config/WorldEdit/settings.json",
            "resourcepacks/Sky.zip",
            "shaderpacks/Water.zip",
        ];
        let excluded = [
            "saves/Valley/session.lock",
            "backups/Valley/session.lock",
            "config/auth/players.json",
            "config/mod/refreshToken.json",
            "config/mod/old.LOG.2.gz",
            "config/mod/skin-cache/images.db",
            "assets/Objects/ab/blob",
            "logs/latest.log",
        ];
        write_files(&game, &included);
        write_files(&game, &excluded);
        let active = File::open(game.join("saves/Valley/session.lock")).unwrap();
        active.lock().unwrap();
        assert!(duplicate(root, &original.id, "In use".into()).is_err());
        drop(active);
        let covers = root.join("covers");
        fs::create_dir(&covers).unwrap();
        fs::write(covers.join(&original.id), "cover").unwrap();
        let row = duplicate(root, &original.id, "Copy".into()).unwrap();
        let copy = runtime::game_dir(root, &row.id).unwrap();
        for path in included {
            assert_eq!(fs::read_to_string(copy.join(path)).unwrap(), path);
            fs::write(copy.join(path), "changed").unwrap();
            assert_eq!(fs::read_to_string(game.join(path)).unwrap(), path);
        }
        for path in excluded {
            assert!(!copy.join(path).exists(), "{path}");
        }
        assert_eq!(fs::read(covers.join(&row.id)).unwrap(), b"cover");
        fs::write(covers.join(&row.id), "changed").unwrap();
        assert_eq!(fs::read(covers.join(&original.id)).unwrap(), b"cover");
    }

    #[test]
    fn template_seeds_independent_inputs_and_cover_without_player_or_launcher_state() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let root = &base.join("data");
        let games = base.join("external");
        crate::preferences::save(
            root,
            crate::preferences::Preferences {
                games: games.to_str().unwrap().into(),
                ..Default::default()
            },
        )
        .unwrap();
        let instances = root.join("instances");
        let row = library::create_record(
            &instances,
            library::Creation::new("Base".into(), Some("grass".into()), None).unwrap(),
            "1.21.11".into(),
            Loader::Fabric("0.16.14".into()),
            6144,
            (
                library::JavaSettings {
                    path: base.join("jdk").to_string_lossy().into_owned(),
                    args: vec!["-XX:+UseG1GC".into()],
                },
                library::LaunchSettings {
                    width: 1280,
                    ..Default::default()
                },
            ),
            false,
        )
        .unwrap();
        let id = &row.id;
        library::organize(root, std::slice::from_ref(id), "Bases").unwrap();
        library::set_template(root, id, true).unwrap();
        library::update(&instances, id, row.name, row.memory_mb, false, true).unwrap();
        library::played(&instances, id).unwrap();
        let original = runtime::instance(root, id).unwrap();
        let game = games.join(id);
        let inputs = [
            "mods/active.jar",
            "mods/disabled.jar.disabled",
            "mods/cache-fix.jar",
            "mods/skin-cache.jar.disabled",
            "config/mod/common.json",
            "defaultconfigs/client.toml",
            "options.txt",
            "resourcepacks/Sky.zip",
            "shaderpacks/Water.zip",
            "kubejs/scripts/setup.js",
        ];
        let private = [
            "accounts.json",
            "config/Accounts.json",
            "config/mod/auth/user.json",
            "config/mod/accessToken.json",
            "config/mod/.sessions/client.json",
            "config/development/player.json",
            "config/Valley/level.dat",
            "config/Valley/icon.png",
            "config/mod/region/r.0.0.mca",
            "config/mod/old.LOG.1.gz",
            "saves/Valley/level.dat",
            "backups/Valley.zip",
            "servers.dat",
            "screenshots/user.png",
            "logs/latest.log",
            "launcher.log",
            "crash-reports/crash.txt",
            "runtime/libraries/shared.jar",
            ".dimensions-backups/old.zip",
            "unknown/private.txt",
        ];
        write_files(&game, &inputs);
        write_files(&game, &private);
        let covers = root.join("covers");
        fs::create_dir(&covers).unwrap();
        fs::write(covers.join(id), "cover").unwrap();
        let copy = from_template(root, id, "  New  ".into()).unwrap();
        assert_ne!(copy.id, *id);
        assert_eq!(copy.name, "New");
        assert_eq!(copy.version, original.version);
        assert_eq!(copy.loader, original.loader);
        assert_eq!(copy.memory_mb, original.memory_mb);
        assert_eq!(copy.java, original.java);
        assert_eq!(copy.launch, original.launch);
        assert_eq!(copy.icon, original.icon);
        assert!(copy.group.is_empty() && !copy.template && !copy.archived && !copy.pinned);
        assert_eq!(copy.last_played, 0);
        assert_eq!(development(root, &copy).unwrap(), None);
        assert_eq!(runtime::instance(root, &copy.id).unwrap(), copy);
        let destination = games.join(&copy.id);
        for file in private {
            assert!(!destination.join(file).exists(), "{file}");
        }
        for file in inputs {
            assert_eq!(fs::read_to_string(destination.join(file)).unwrap(), file);
            fs::write(destination.join(file), "changed").unwrap();
            assert_eq!(fs::read_to_string(game.join(file)).unwrap(), file);
        }
        assert_eq!(fs::read(covers.join(&copy.id)).unwrap(), b"cover");
        fs::write(covers.join(&copy.id), "changed").unwrap();
        assert_eq!(fs::read(covers.join(id)).unwrap(), b"cover");
        assert_eq!(runtime::instance(root, id).unwrap(), original);
        assert!(!root.join("games").exists());
    }

    #[test]
    fn only_marked_idle_regular_instances_can_seed_a_template_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let instances = root.join("instances");
        let base = source(root);
        let id = &base.id;
        let copy = || from_template(root, id, "Copy".into());
        assert!(copy().is_err());
        assert!(!root.join("games").exists());
        library::set_template(root, id, true).unwrap();
        let lock = runtime::instance_lock(root, id).unwrap();
        assert!(copy().is_err());
        drop(lock);
        library::batch_archive(&instances, std::slice::from_ref(id), true).unwrap();
        assert!(copy().is_err());
        library::batch_archive(&instances, std::slice::from_ref(id), false).unwrap();
        library::set_template(root, id, false).unwrap();
        assert!(copy().is_err());
        assert_eq!(runtime::instance(root, id).unwrap(), base);
        let players = develop(root, id, 2, 2048, None).unwrap();
        let player = &players[0];
        let ids = [id.clone(), player.id.clone()];
        assert!(library::organize(root, &ids, "Team").is_err());
        assert!(library::set_template(root, &player.id, true).is_err());
        let mut marked = serde_json::to_value(player).unwrap();
        marked["template"] = true.into();
        let file = instances.join(format!("{}.json", player.id));
        fs::write(file, marked.to_string()).unwrap();
        assert!(from_template(root, &player.id, "Copy".into()).is_err());
        fs::remove_file(root.join("development").join(format!("{}.json", player.id))).unwrap();
        assert!(from_template(root, &player.id, "Copy".into()).is_err());
        assert!(library::set_template(root, &player.id, false).is_err());
        assert!(runtime::instance(root, id).unwrap().group.is_empty());
        assert_eq!(library::list(&instances).unwrap().len(), 3);
    }

    #[test]
    fn unused_template_is_reusable_and_failures_publish_no_partial_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = source(root).id;
        library::set_template(root, &id, true).unwrap();
        let first = from_template(root, &id, "First".into()).unwrap();
        let second = from_template(root, &id, "Second".into()).unwrap();
        assert_ne!(first.id, second.id);
        let dir = root.join("instances");
        let before = library::list(&dir).unwrap();
        assert!(from_template(root, &id, "   ".into()).is_err());
        let game = runtime::game_dir(root, &id).unwrap();
        write_files(&game, &["config/normal.json", "saves/Base/level.dat"]);
        fs::hard_link(game.join("saves/Base/level.dat"), game.join("config/alias")).unwrap();
        assert!(from_template(root, &id, "Unsafe".into()).is_err());
        assert_eq!(library::list(&dir).unwrap(), before);
        assert_eq!(fs::read_dir(root.join("games")).unwrap().count(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn template_operations_do_not_follow_game_lock_input_or_cover_links() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let base = source(root);
        let id = &base.id;
        library::set_template(root, id, true).unwrap();
        let games = root.join("games");
        let outside = root.join("outside");
        fs::create_dir(&games).unwrap();
        fs::create_dir(&outside).unwrap();
        let game = games.join(id);
        let reject = || {
            assert!(library::organize(root, std::slice::from_ref(id), "Other").is_err());
            assert!(library::set_template(root, id, false).is_err());
            assert!(from_template(root, id, "Copy".into()).is_err());
        };
        symlink(&outside, &game).unwrap();
        reject();
        fs::remove_file(&game).unwrap();
        fs::create_dir(&game).unwrap();
        let lock = game.join("runtime.lock");
        symlink(outside.join("lock"), &lock).unwrap();
        reject();
        fs::remove_file(lock).unwrap();
        fs::create_dir(root.join("covers")).unwrap();
        for path in [game.join("mods"), root.join("covers").join(id)] {
            symlink(&outside, &path).unwrap();
            assert!(from_template(root, id, "Copy".into()).is_err());
            fs::remove_file(path).unwrap();
        }
        assert!(fs::read_dir(outside).unwrap().next().is_none());
        assert_eq!(fs::read_dir(games).unwrap().count(), 1);
        let rows = library::list(&root.join("instances")).unwrap();
        assert_eq!(rows.len(), 1);
        assert!(rows[0].template && rows[0].group.is_empty());
    }

    #[test]
    fn version_trial_publishes_a_separate_world_only_after_validation() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let mut original = source(root);
        original.java.args.push("-XX:+UseG1GC".into());
        library::save_java(root, &original.id, original.java.clone()).unwrap();
        let game = runtime::game_dir(root, &original.id).unwrap();
        let level = "saves/Valley/level.dat";
        write_files(&game, &[level]);
        let trial = |version: &str| {
            duplicate_as(
                root,
                &original.id,
                "Trial".into(),
                Some((version.into(), Loader::Vanilla)),
            )
        };
        assert!(trial("../26.3").is_err());
        assert_eq!(library::list(&root.join("instances")).unwrap().len(), 1);
        let copy = trial("1.21.11").unwrap();
        assert_eq!(copy.version, "1.21.11");
        assert_eq!(copy.java, library::JavaSettings::default());
        assert_eq!(copy.loader, Loader::Vanilla);
        let copied = runtime::game_dir(root, &copy.id).unwrap().join(level);
        assert_eq!(fs::read_to_string(&copied).unwrap(), level);
        fs::write(copied, "migrated").unwrap();
        assert_eq!(fs::read_to_string(game.join(level)).unwrap(), level);
        assert_eq!(runtime::instance(root, &original.id).unwrap(), original);
    }

    #[test]
    fn development_players_have_private_game_files_and_persistent_identities() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let root = &base.join("data");
        let games = base.join("external");
        crate::preferences::save(
            root,
            crate::preferences::Preferences {
                games: games.to_str().unwrap().into(),
                ..Default::default()
            },
        )
        .unwrap();
        let original = source(root);
        let game = runtime::game_dir(root, &original.id).unwrap();
        let excluded = [
            "saves/world/level.dat",
            "screenshots/photo.png",
            "servers.dat",
            "servers.dat_old",
            "accounts.json",
            "config/Accounts.json",
            "config/servers.dat",
            "backups/World.zip",
            "schematics/base.litematic",
            "hotbar.nbt",
            "journeymap/data/sp/World/map.png",
            "XaeroWaypoints/World/waypoints.txt",
            "XaeroWorldMap/World/region.zip",
            "config/mod/.SaVeS/World/data.dat",
            "config/mod/Backups/old.zip",
            "config/mod/Valley/level.dat",
            "config/mod/Valley/icon.png",
            "config/mod/region/r.0.0.mca",
            "config/mod/Damaged/LEVEL.DAT_OLD",
            "config/mod/Damaged/player.dat",
            "config/mod/credentials-old.json",
            "config/mod/access_token.json",
            "config/mod/.Sessions/player.json",
            "config/mod/debug-Logs/latest.txt",
            "config/mod/texture.CACHE.bak",
            "config/mod/Assets/Indexes/1.json",
            "config/mod/runtime/libraries/game.jar",
            "config/mod/launcher_profiles_microsoft_store.json",
            "launcher.log",
            "runtime/libraries/shared.jar",
        ];
        let included = [
            "mods/test.jar",
            "config/test.json",
            "options.txt",
            "kubejs/assets/minecraft/textures/block/oak_log.png",
        ];
        write_files(&game, &excluded);
        write_files(&game, &included);
        let rows = develop(root, &original.id, 4, 3072, Some("localhost:25565")).unwrap();
        assert_eq!(rows.len(), 4);
        let mut players = std::collections::HashSet::new();
        for row in &rows {
            assert_eq!(runtime::instance(root, &row.id).unwrap(), *row);
            assert_eq!(row.version, original.version);
            assert!(row.loader.supported_fabric().unwrap());
            assert_eq!(row.memory_mb, 3072);
            let (player, server) = development(root, row).unwrap().unwrap();
            assert_eq!(server.as_deref(), Some("localhost:25565"));
            assert!(player.len() <= 16 && players.insert(player));
            let copy = games.join(&row.id);
            for path in excluded {
                assert!(!copy.join(path).exists(), "{path}");
            }
            for path in included {
                assert_eq!(fs::read_to_string(copy.join(path)).unwrap(), path);
                fs::write(copy.join(path), "changed").unwrap();
            }
        }
        for path in included.into_iter().chain(excluded) {
            assert_eq!(fs::read_to_string(game.join(path)).unwrap(), path);
        }
    }

    #[test]
    fn menu_clients_keep_new_worlds_and_require_explicit_markers() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().canonicalize().unwrap();
        let original = source(root);
        for row in develop(root, &original.id, 2, 1024, None).unwrap() {
            let id = &row.id;
            let dir = root.join("development");
            let marker = dir.join(format!("{id}.json"));
            let game = runtime::game_dir(root, id).unwrap();
            let world = "saves/New World/level.dat";
            fs::create_dir_all(game.join("saves/New World")).unwrap();
            fs::write(game.join(world), "new world").unwrap();
            assert_eq!(
                development(root, &row).unwrap(),
                Some((row.name.clone(), None))
            );
            let valid = fs::read(&marker).unwrap();
            let mut malformed: serde_json::Value = serde_json::from_slice(&valid).unwrap();
            malformed.as_object_mut().unwrap().remove("server");
            fs::write(&marker, malformed.to_string()).unwrap();
            assert!(discard(root, id).is_err());
            assert!(development(root, &row).is_err());
            fs::remove_file(&marker).unwrap();
            assert!(development(root, &row).is_err());
            assert!(library::save_java(root, id, library::JavaSettings::default()).is_err());
            assert!(library::change_version(root, id, "26.4.1".into(), Loader::Vanilla).is_err());
            assert!(discard(root, id).is_err());
            fs::write(&marker, valid).unwrap();
            discard(root, id).unwrap();
            assert!(!game.exists());
            assert_eq!(fs::read(dir.join(id).join(world)).unwrap(), b"new world");
        }
    }

    #[test]
    fn discard_retains_development_worlds_outside_the_standard_save_tree() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let base = source(root);
        let players = develop(root, &base.id, 2, 2048, None).unwrap();
        for (row, path) in players
            .iter()
            .zip(["config/Valley/level.dat", "custom/LEVEL.DAT_OLD"])
        {
            let game = runtime::game_dir(root, &row.id).unwrap();
            write_files(&game, &[path]);
            assert!(discard(root, &row.id).is_err());
            assert_eq!(fs::read_to_string(game.join(path)).unwrap(), path);
            assert_eq!(runtime::instance(root, &row.id).unwrap(), *row);
        }
    }

    #[test]
    fn discard_rejects_same_size_corruption_and_inventory_changes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let base = source(root);
        let row = &develop(root, &base.id, 2, 2048, None).unwrap()[0];
        let game = runtime::game_dir(root, &row.id).unwrap();
        let level = "saves/Valley/level.dat";
        write_files(&game, &[level]);
        fs::create_dir(game.join("saves/Valley/empty")).unwrap();
        for change in ["bytes", "empty", "extra"] {
            let pending = Discard::stage(root, &row.id).unwrap();
            let copy = pending.archive.as_ref().unwrap().path();
            match change {
                "bytes" => fs::write(copy.join(level), vec![0; level.len()]).unwrap(),
                "empty" => fs::rename(copy.join("saves/Valley/empty"), copy.join("other")).unwrap(),
                _ => fs::write(copy.join("saves/Valley/session.lock"), "extra").unwrap(),
            }
            assert!(pending.commit().is_err(), "{change}");
            assert_eq!(fs::read_to_string(game.join(level)).unwrap(), level);
            assert_eq!(runtime::instance(root, &row.id).unwrap(), *row);
            assert!(development(root, row).unwrap().is_some());
            assert!(!root.join("development").join(&row.id).exists());
        }
    }

    #[test]
    fn failed_discard_never_cleans_up_a_replacement_archive_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let base = source(root);
        let row = &develop(root, &base.id, 2, 2048, None).unwrap()[0];
        let game = runtime::game_dir(root, &row.id).unwrap();
        write_files(&game, &["servers.dat"]);
        let pending = Discard::stage(root, &row.id).unwrap();
        let stage = pending.archive.as_ref().unwrap().path();
        fs::rename(stage, root.join("moved")).unwrap();
        let replacement = stage.join("unrelated");
        fs::create_dir(stage).unwrap();
        fs::write(&replacement, "keep").unwrap();
        assert!(pending.commit().is_err());
        assert_eq!(fs::read(replacement).unwrap(), b"keep");
        assert_eq!(fs::read(game.join("servers.dat")).unwrap(), b"servers.dat");
    }

    #[test]
    fn discard_holds_world_leases_and_rolls_back_late_writes() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let base = source(root);
        let row = &develop(root, &base.id, 2, 2048, None).unwrap()[0];
        let game = runtime::game_dir(root, &row.id).unwrap();
        let world = game.join("saves/Valley");
        write_files(
            &game,
            &[
                "saves/Valley/level.dat",
                "saves/Valley/session.lock",
                "custom/mod/data",
            ],
        );
        let reader = runtime::world_lease::read(&world).unwrap();
        assert!(discard(root, &row.id).is_err());
        drop(reader);
        let pending = Discard::stage(root, &row.id).unwrap();
        assert!(runtime::world_lease::read(&world).is_err());
        fs::write(world.join("level.dat"), "late write").unwrap();
        assert!(pending.commit().is_err());
        assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"late write");

        // The new world is below an ignored directory, so no archived parent
        // stamp changes. Only the post-rename scan can catch it.
        let pending = Discard::stage(root, &row.id).unwrap();
        let late = game.join("custom/mod/level.dat_old");
        fs::write(&late, "recovery").unwrap();
        assert!(pending.commit().is_err());
        assert_eq!(fs::read(late).unwrap(), b"recovery");
        assert_eq!(runtime::instance(root, &row.id).unwrap(), *row);
        assert!(development(root, row).unwrap().is_some());
        assert!(!root.join("development").join(&row.id).exists());
        assert!(runtime::world_lease::write(&world).is_ok());
    }

    #[test]
    fn interrupted_discard_restores_the_record_and_game_then_keeps_the_original_on_retry() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let base = source(root);
        let row = &develop(root, &base.id, 2, 2048, None).unwrap()[0];
        let id = &row.id;
        let game = runtime::game_dir(root, id).unwrap();
        let level = "saves/Valley/level.dat";
        write_files(&game, &[level, "config/mod.json"]);
        let dir = root.join("development");
        let held = format!(".discarded-{id}.json");
        let hidden = game.with_file_name(format!(".discarded-{id}"));
        let marker = fs::read(dir.join(format!("{id}.json"))).unwrap();
        let record = fs::read(root.join("instances").join(format!("{id}.json"))).unwrap();
        // Fail the final move, after both the record and game were hidden.
        fs::write(dir.join(&held), "occupied").unwrap();
        assert!(discard(root, id).is_err());
        assert_eq!(fs::read(dir.join(&held)).unwrap(), b"occupied");
        assert_eq!(fs::read_to_string(game.join(level)).unwrap(), level);
        assert_eq!(runtime::instance(root, id).unwrap(), *row);
        assert!(development(root, row).unwrap().is_some());
        assert!(!hidden.exists() && !dir.join(id).exists());
        fs::remove_file(dir.join(&held)).unwrap();
        discard(root, id).unwrap();
        assert_eq!(fs::read(dir.join(&held)).unwrap(), marker);
        assert_eq!(
            fs::read(root.join("instances").join(&held)).unwrap(),
            record
        );
        fs::write(dir.join(id).join(level), "changed").unwrap();
        assert_eq!(fs::read_to_string(hidden.join(level)).unwrap(), level);
        assert_eq!(
            fs::read(hidden.join("config/mod.json")).unwrap(),
            b"config/mod.json"
        );
    }

    #[test]
    fn discard_archives_client_outputs_but_not_seed_files_or_cache() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().canonicalize().unwrap();
        let original = source(root);
        let source = runtime::game_dir(root, &original.id).unwrap();
        let seed = ["mods/test.jar", "config/test.json", "options.txt"];
        write_files(&source, &seed);
        let rows = develop(root, &original.id, 2, 2048, Some("[::1]:25565")).unwrap();
        let id = &rows[0].id;
        let game = runtime::game_dir(root, id).unwrap();
        let created = [
            "Saves/Valley/level.dat",
            "Saves/Valley/data/session.lock",
            "Backups/Valley/cache/data.bin",
            "Backups/Valley.zip",
            "screenshots/New.png",
            "schematics/bridge.litematic",
            "hotbar.nbt",
            "servers.dat",
            "journeymap/data/sp/Valley/map.png",
            "logs/latest.log",
        ];
        let ignored = ["Saves/Valley/session.lock", "cache/file", "accounts.json"];
        write_files(&game, &created);
        write_files(&game, &ignored);
        discard(root, id).unwrap();
        let archive = root.join("development").join(id);
        for path in created {
            assert_eq!(fs::read_to_string(archive.join(path)).unwrap(), path);
        }
        for path in seed.into_iter().chain(ignored) {
            assert!(!archive.join(path).exists(), "{path}");
        }
        discard(root, &rows[1].id).unwrap();
        assert!(!root.join("development").join(&rows[1].id).exists());
        let hidden = game.with_file_name(format!(".discarded-{}", rows[1].id));
        assert_eq!(
            fs::read(hidden.join("mods/test.jar")).unwrap(),
            b"mods/test.jar"
        );
    }

    #[test]
    fn development_requires_a_local_port_valid_settings_and_an_idle_source() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().canonicalize().unwrap();
        let original = source(root);
        let start =
            |count, memory, server: &str| develop(root, &original.id, count, memory, Some(server));
        for server in [
            "",
            "localhost",
            "localhost:0",
            "localhost:+80",
            "localhost:65536",
            "localhost:80/path",
            "localhost.example:80",
            "localhost@remote:25565",
            "0.0.0.0:25565",
            "[::]:25565",
        ] {
            assert!(start(2, 2048, server).is_err(), "{server}");
        }
        for (count, memory) in [(1, 2048), (5, 2048), (2, 1023), (2, 32769)] {
            assert!(start(count, memory, "localhost:1").is_err());
        }
        let _lock = runtime::instance_lock(root, &original.id).unwrap();
        assert!(start(2, 2048, "localhost:1").is_err());
        assert_eq!(library::list(&root.join("instances")).unwrap(), [original]);
        assert_eq!(fs::read_dir(root.join("games")).unwrap().count(), 1);
    }

    #[test]
    fn a_late_publication_collision_rolls_back_only_this_batch() {
        let tmp = tempfile::tempdir().unwrap();
        let instances = tmp.path().join("instances");
        let stage = tmp.path().join("stage");
        let first = library::create(
            &stage,
            "One".into(),
            "26.3".into(),
            crate::library::Loader::Fabric("0.20.1".into()),
        )
        .unwrap();
        let second = library::create(
            &stage,
            "Two".into(),
            "26.3".into(),
            crate::library::Loader::Fabric("0.20.1".into()),
        )
        .unwrap();
        fs::create_dir(&instances).unwrap();
        let reserved = instances.join(format!("{}.json", second.id));
        fs::write(&reserved, "existing").unwrap();
        let first_path = instances.join(format!("{}.json", first.id));
        assert!(publish_records(&stage, &instances, &[first, second]).is_err());
        assert!(!first_path.exists());
        assert_eq!(fs::read_to_string(reserved).unwrap(), "existing");
    }

    #[test]
    fn discard_requires_a_matching_marker_and_lock_and_keeps_reports() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().canonicalize().unwrap();
        let original = source(root);
        let rows = develop(root, &original.id, 2, 1024, Some("127.0.0.1:65535")).unwrap();
        let id = &rows[0].id;
        let dir = root.join("development");
        let marker = dir.join(format!("{id}.json"));
        let game = runtime::game_dir(root, id).unwrap();
        let archive = dir.join(id);
        let crash = "crash-reports/crash.txt";
        fs::create_dir(game.join("crash-reports")).unwrap();
        fs::write(game.join(crash), "report").unwrap();
        fs::write(game.join("launcher.log"), "log").unwrap();
        assert!(discard(root, &original.id).is_err());
        let misplaced = dir.join(format!("{}.json", original.id));
        fs::copy(&marker, &misplaced).unwrap();
        assert!(discard(root, &original.id).is_err());
        let json = fs::read_to_string(&marker).unwrap();
        fs::write(
            &misplaced,
            json.replace(id, &original.id)
                .replace(&rows[0].name, &original.name),
        )
        .unwrap();
        assert!(discard(root, &original.id).is_err());
        fs::write(&marker, json.replace("127.0.0.1", "remote.example")).unwrap();
        assert!(development(root, &rows[0]).is_err());
        assert!(discard(root, id).is_err());
        fs::write(&marker, json).unwrap();
        let lock = runtime::instance_lock(root, id).unwrap();
        assert!(discard(root, id).is_err());
        drop(lock);
        fs::write(&archive, "unrelated").unwrap();
        assert!(discard(root, id).is_err());
        assert_eq!(fs::read_to_string(&archive).unwrap(), "unrelated");
        assert_eq!(fs::read_to_string(game.join(crash)).unwrap(), "report");
        fs::remove_file(&archive).unwrap();
        discard(root, id).unwrap();
        assert!(!game.exists() && !marker.exists());
        assert!(runtime::instance(root, id).is_err());
        assert_eq!(
            fs::read_to_string(archive.join("launcher.log")).unwrap(),
            "log"
        );
        assert_eq!(fs::read_to_string(archive.join(crash)).unwrap(), "report");
        assert!(!archive.join("runtime.lock").exists());
        assert_eq!(runtime::instance(root, &original.id).unwrap(), original);
        discard(root, &rows[1].id).unwrap();
        assert!(!dir.join(&rows[1].id).exists());
    }

    #[test]
    fn hard_links_cannot_smuggle_source_data_or_allow_partial_discard() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().canonicalize().unwrap();
        let original = source(root);
        let game = runtime::game_dir(root, &original.id).unwrap();
        write_files(&game, &["saves/Valley/level.dat", "config/settings.json"]);
        let world = game.join("saves/Valley/level.dat");
        let alias = game.join("config/mod.dat");
        fs::hard_link(&world, &alias).unwrap();
        assert!(develop(root, &original.id, 2, 2048, None).is_err());
        assert!(duplicate(root, &original.id, "Copy".into()).is_err());
        fs::remove_file(alias).unwrap();
        let rows = develop(root, &original.id, 2, 2048, None).unwrap();
        let id = &rows[0].id;
        let client = runtime::game_dir(root, id).unwrap();
        write_files(&client, &["screenshots/New.png", "backups/New/level.dat"]);
        fs::hard_link(&world, client.join("backups/linked.dat")).unwrap();
        assert!(discard(root, id).is_err());
        assert_eq!(runtime::instance(root, id).unwrap(), rows[0]);
        assert!(development(root, &rows[0]).unwrap().is_some());
        assert!(!root.join("development").join(id).exists());
        assert_eq!(
            fs::read(client.join("screenshots/New.png")).unwrap(),
            b"screenshots/New.png"
        );
        assert_eq!(fs::read(world).unwrap(), b"saves/Valley/level.dat");
    }

    #[cfg(unix)]
    #[test]
    fn development_does_not_follow_links_into_private_files() {
        use std::os::unix::fs::symlink;
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().canonicalize().unwrap();
        let original = source(root);
        let game = runtime::game_dir(root, &original.id).unwrap();
        let private = root.join("accounts.json");
        fs::write(&private, "private").unwrap();
        symlink(&private, game.join("mods")).unwrap();
        let start = || develop(root, &original.id, 2, 2048, Some("[::1]:1"));
        assert!(start().is_err());
        fs::remove_file(game.join("mods")).unwrap();
        symlink(&private, game.join("saves")).unwrap();
        let rows = start().unwrap();
        let id = &rows[0].id;
        let copy = runtime::game_dir(root, id).unwrap();
        symlink(&private, copy.join("launcher.log")).unwrap();
        assert!(discard(root, id).is_err());
        assert!(development(root, &rows[0]).unwrap().is_some());
        assert_eq!(fs::read_to_string(private).unwrap(), "private");
        assert!(!root.join("development").join(id).exists());
    }

    #[test]
    fn rejects_invalid_or_ambiguous_components() {
        for extra in [
            r#"{"uid":"net.fabricmc.intermediary"}"#,
            r#"{"uid":"net.fabricmc.fabric-loader"}"#,
            r#"{"uid":"net.fabricmc.fabric-loader","version":"../0.16.14"}"#,
            r#"{"uid":"net.fabricmc.fabric-loader","version":"0.16.14"},{"uid":"net.fabricmc.fabric-loader","version":"0.16.15"}"#,
        ] {
            let json = format!(
                r#"{{"components":[{{"uid":"net.minecraft","version":"1.21.11"}},{extra}]}}"#
            );
            assert!(components(&json).is_err(), "{extra}");
        }
        assert!(
            components(r#"{"components":[{"uid":"net.minecraft","version":"../1.21.11"}]}"#)
                .is_err()
        );
    }

    #[test]
    fn fabric_review_preparation_and_duplicate_use_the_pack_version() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let root = base.join("Dimensions");
        let src = base.join("Fjord/instances/Opal");
        fs::create_dir_all(src.join("minecraft")).unwrap();
        fs::write(src.join("instance.cfg"), "name=Opal").unwrap();
        fs::write(
            src.join("mmc-pack.json"),
            r#"{"components":[
            {"uid":"net.fabricmc.fabric-loader","version":"0.17.3"},
            {"uid":"net.fabricmc.intermediary"},
            {"uid":"net.minecraft","version":"1.21.11"}
        ]}"#,
        )
        .unwrap();
        let review = inspect(&src).unwrap();
        assert!(review.fabric);
        assert_eq!(review.loader, "0.17.3");
        let expected = Loader::Fabric(review.loader);
        let result = import_with(
            &root,
            &src,
            review.name.clone(),
            &review.fingerprint,
            false,
            |runtime, game, loader| {
                assert_eq!(runtime, root.join("runtime"));
                assert_eq!(game, "1.21.11");
                assert_eq!(loader, &expected);
                Err("preparation failed".into())
            },
        );
        assert_eq!(result.unwrap_err(), "preparation failed");
        assert!(library::list(&root.join("instances")).unwrap().is_empty());
        let row = import_with(
            &root,
            &src,
            review.name,
            &review.fingerprint,
            false,
            |_, _, loader| {
                assert_eq!(loader, &expected);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(row.loader, expected);
        let copy = duplicate(&root, &row.id, "Copy".into()).unwrap();
        assert_eq!(copy.loader, expected);
    }

    #[test]
    fn reviewed_instance_and_copy_have_independent_worlds() {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let root = base.join("Dimensions");
        let src = base.join("Prism/instances/Opal");
        let game = src.join(".minecraft");
        fs::create_dir_all(game.join("saves/Frost")).unwrap();
        fs::write(
            src.join("instance.cfg"),
            "name=Opal\nOverrideMemory=true\nMaxMemAlloc=4096",
        )
        .unwrap();
        fs::write(
            src.join("mmc-pack.json"),
            r#"{"components":[{"uid":"net.minecraft","version":"26.4.1"}]}"#,
        )
        .unwrap();
        fs::write(game.join("accounts.json"), "ignored").unwrap();
        let file = "saves/Frost/level.dat";
        fs::write(game.join(file), "world").unwrap();
        let stale = inspect(&src).unwrap();
        fs::write(game.join(file), "new world").unwrap();
        assert!(import(&root, &src, "stale".into(), &stale.fingerprint).is_err());
        let review = inspect(&src).unwrap();
        assert_eq!(review.files, 1);
        assert!(!review.fabric);
        assert!(review.loader.is_empty());
        #[cfg(unix)]
        fs::set_permissions(&src, fs::metadata(&src).unwrap().permissions()).unwrap();
        let row = import(&root, &src, review.name, &review.fingerprint).unwrap();
        assert_eq!(row.memory_mb, 4096);
        let copy = duplicate(&root, &row.id, "Copy".into()).unwrap();
        let original = runtime::game_dir(&root, &row.id).unwrap();
        let second = runtime::game_dir(&root, &copy.id).unwrap();
        assert!(!original.join("accounts.json").exists());
        fs::write(second.join(file), "changed").unwrap();
        for dir in [&original, &game] {
            assert_eq!(fs::read_to_string(dir.join(file)).unwrap(), "new world");
        }
        let _lock = runtime::instance_lock(&root, &row.id).unwrap();
        assert!(duplicate(&root, &row.id, "Busy".into()).is_err());
        assert_eq!(library::list(&root.join("instances")).unwrap().len(), 2);
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(&original, game.join("mods")).unwrap();
            assert!(inspect(&src).is_err());
        }
    }
}
