use crate::{
    library::{self, Instance, Loader},
    manifest, runtime,
};
use serde::Deserialize;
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

pub(crate) mod branch_inputs;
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
    Worlds,
}

impl Contents {
    // The game directory also serves as Java's home. Only seed game inputs;
    // player data goes into full copies, never templates.
    fn root(self, name: &str) -> Option<Self> {
        match name {
            "saves" | "backups" if !matches!(self, Self::Inputs) => Some(Self::Worlds),
            "screenshots" | "servers.dat" | "servers.dat_old" | "hotbar.nbt" | "schematics"
            | "journeymap" | "xaerowaypoints" | "xaeroworldmap" | "replay_recordings" => {
                (!matches!(self, Self::Inputs)).then_some(self)
            }
            "mods" | "config" | "defaultconfigs" | "resourcepacks" | "shaderpacks"
            | "datapacks" | "texturepacks" | "assets" | "kubejs" | "scripts" | "global_packs"
            | "openloader" | "options.txt" | "optionsof.txt" | "optionsshaders.txt" => Some(self),
            _ => None,
        }
    }

    fn excluded(self, name: &str) -> bool {
        if matches!(name, ".dimensions-run" | ".dimensions-active-run.json") {
            return true;
        }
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
            "Move the world at {} to a safe location before copying or removing this instance",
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
                if depth > 0 && matches!(contents, Contents::Worlds) {
                    // World data is opaque, including mod-specific files named like caches.
                    if depth == 2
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

    fn copy(&self, game: &Path, destination: &Path) -> io::Result<Vec<File>> {
        let mut world_locks = Vec::new();
        for (path, stamp) in &self.entries {
            let relative = path.strip_prefix(game).map_err(io::Error::other)?;
            if stamp.directory {
                stamp.verify(path)?;
                if relative
                    .parent()
                    .is_some_and(|p| p.as_os_str().eq_ignore_ascii_case("saves"))
                {
                    world_locks.push(runtime::world_lease::read(path)?);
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
            }
        }
        Ok(world_locks)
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
        crate::runtime::projection::ensure_settled(&game)?;
        crate::mods::ensure_settled(&game)?;
        let lock = if Self::stamp(&game).map_err(message)?.is_some() {
            let file =
                crate::worlds::open_file(&game.join("runtime.lock"), false).map_err(message)?;
            file.try_lock()
                .map_err(|_| "A game or installation is already active")?;
            #[cfg(windows)]
            runtime::check_game_lease(&game)?;
            Some(file)
        } else {
            None
        };
        crate::runtime::projection::ensure_settled(&game)?;
        crate::mods::ensure_settled(&game)?;
        Ok(Self { game, lock })
    }

    pub(crate) fn verify(&self) -> io::Result<()> {
        let held = self
            .lock
            .as_ref()
            .map(|f| Stamp::new(f.metadata()?))
            .transpose()?;
        crate::runtime::projection::ensure_settled(&self.game).map_err(io::Error::other)?;
        crate::mods::ensure_settled(&self.game).map_err(io::Error::other)?;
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
    crate::mod_queue::ensure_settled(&game)?;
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
        crate::prepare_instance(&root.join("runtime"), version, loader)?;
    }
    copy_instance(root, &game, original, name, target, Contents::Instance)
}

pub fn from_template(root: &Path, id: &str, name: String) -> Result<Instance, String> {
    let original = runtime::instance(root, id)?;
    if !original.template {
        return Err("Select an active, regular template".into());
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
            )
        },
        || {
            if cover(root, id)? != image
                || runtime::instance(root, id).map_err(io::Error::other)? != original
            {
                return Err(io::Error::other(CHANGED));
            }
            Ok(())
        },
    )
}

/// Identifies records left by the removed multiplayer debugging feature.
///
/// The legacy record bit or any marker entry excludes the record. Marker contents
/// are deliberately never parsed: corrupt files and non-regular entries remain
/// excluded, and this compatibility probe never modifies user data.
pub fn legacy_player(root: &Path, row: &Instance) -> Result<bool, String> {
    if row.legacy_player {
        return Ok(true);
    }
    let marker = root.join("development").join(format!("{}.json", row.id));
    match fs::symlink_metadata(&marker) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
        Ok(_) => Ok(true),
    }
}

fn stage_game(games: &Path, id: &str, source: &Path, tree: &Tree) -> io::Result<TempDir> {
    // Reserve the exact UUID exclusively on the destination volume.
    let game = Builder::new().prefix(id).rand_bytes(0).tempdir_in(games)?;
    tree.copy(source, game.path())?;
    Ok(game)
}

pub(crate) fn publish_record(stage: &Path, instances: &Path, row: &Instance) -> Result<(), String> {
    let filename = format!("{}.json", row.id);
    TempPath::try_from_path(stage.join(&filename))
        .map_err(message)?
        .persist_noclobber(instances.join(filename))
        .map_err(|e| e.error.to_string())?;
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
    publish_record(stage.path(), &instances, &instance)?;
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
        assert!(!legacy_player(root, &copy).unwrap());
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

        library::set_template(root, id, true).unwrap();
        let legacy = root.join("development");
        fs::create_dir(&legacy).unwrap();
        let marker = legacy.join(format!("{id}.json"));
        fs::write(&marker, b"{corrupt legacy marker").unwrap();
        assert!(legacy_player(root, &base).unwrap());
        assert!(runtime::instance(root, id).is_err());
        assert!(duplicate(root, id, "Cannot promote".into()).is_err());
        assert!(copy().is_err());
        fs::remove_file(&marker).unwrap();
        fs::create_dir(&marker).unwrap();
        assert!(legacy_player(root, &base).unwrap());
        assert!(runtime::instance(root, id).is_err());
        assert!(duplicate(root, id, "Cannot promote".into()).is_err());
        assert!(copy().is_err());
        assert!(library::lookup(&instances, id).unwrap().group.is_empty());
        assert_eq!(library::list(&instances).unwrap().len(), 1);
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
