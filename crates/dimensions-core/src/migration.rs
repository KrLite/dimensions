use crate::{
    library::{self, FABRIC_VERSION, Instance},
    manifest, runtime,
};
use serde::{Deserialize, Serialize};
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

#[derive(Deserialize)]
struct Pack {
    #[serde(rename = "formatVersion")]
    format_version: Option<u32>,
    components: Vec<Component>,
}

#[derive(Deserialize)]
struct Component {
    uid: String,
    #[serde(default)]
    version: String,
}

fn components(json: &str) -> io::Result<(String, bool)> {
    let pack: Pack = serde_json::from_str(json)?;
    if pack.format_version.is_some_and(|v| v != 1) {
        return Err(io::Error::other("Unsupported mmc-pack.json format"));
    }
    let mut minecraft = None;
    let mut fabric = false;
    let mut intermediary = false;
    for component in pack.components {
        match component.uid.as_str() {
            "net.minecraft" if minecraft.is_none() => {
                manifest::release(&component.version).map_err(io::Error::other)?;
                minecraft = Some(component.version);
            }
            "net.fabricmc.fabric-loader" if !fabric => {
                if component.version != FABRIC_VERSION {
                    return Err(io::Error::other(format!(
                        "Unsupported Fabric Loader version: {}. Dimensions uses {FABRIC_VERSION}.",
                        component.version
                    )));
                }
                fabric = true;
            }
            "org.lwjgl3" => (),
            "net.fabricmc.intermediary" => intermediary = true,
            uid => {
                return Err(io::Error::other(format!(
                    "Unsupported or duplicate instance component: {uid}"
                )));
            }
        }
    }
    if intermediary && !fabric {
        return Err(io::Error::other("Missing Fabric Loader version"));
    }
    Ok((
        minecraft.ok_or_else(|| io::Error::other("Missing Minecraft version"))?,
        fabric,
    ))
}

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

#[derive(PartialEq, Eq, Hash)]
struct Stamp {
    directory: bool,
    len: u64,
    modified: SystemTime,
    #[cfg(unix)]
    identity: (u64, u64, i64, i64),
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
        Ok(file.take(self.len.saturating_add(1)))
    }

    fn copy(&self, path: &Path, mut out: File) -> io::Result<()> {
        if io::copy(&mut self.open(path)?, &mut out)? != self.len {
            return Err(io::Error::other(CHANGED));
        }
        Ok(())
    }
}

fn descriptor(path: &Path) -> io::Result<(String, Stamp)> {
    let stamp = Stamp::read(path)?;
    if stamp.directory || stamp.len > 1024 * 1024 {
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
    Development,
    Reports,
}

// The game directory also serves as Java's home. Never import its entire contents.
fn selected(name: &str, depth: usize, contents: Contents) -> bool {
    if matches!(contents, Contents::Reports) {
        return depth > 0
            || matches!(
                name,
                "launcher.log" | "crash-reports" | "saves" | "screenshots"
            );
    }
    if depth == 0 {
        if matches!(
            name,
            "saves" | "screenshots" | "servers.dat" | "servers.dat_old"
        ) {
            return matches!(contents, Contents::Instance);
        }
        return matches!(
            name,
            "mods"
                | "config"
                | "defaultconfigs"
                | "resourcepacks"
                | "shaderpacks"
                | "datapacks"
                | "texturepacks"
                | "assets"
                | "schematics"
                | "kubejs"
                | "scripts"
                | "journeymap"
                | "XaeroWaypoints"
                | "XaeroWorldMap"
                | "options.txt"
                | "optionsof.txt"
                | "optionsshaders.txt"
                | "hotbar.nbt"
        );
    }
    let lower = name.to_ascii_lowercase();
    let stem = lower.trim_start_matches('.').split('.').next().unwrap();
    if matches!(contents, Contents::Development)
        && matches!(stem, "servers" | "saves" | "screenshots")
    {
        return false;
    }
    !matches!(
        stem,
        "cache"
            | "caches"
            | "logs"
            | "crash-reports"
            | "tmp"
            | "temp"
            | "downloads"
            | "server-resource-packs"
            | "profilekeys"
            | "usercache"
            | "usernamecache"
            | "launcher_profiles"
            | "credentials"
            | "tokens"
            | "authme"
            | "ias"
            | "reauth"
    ) && !lower.contains("account")
        && !lower.ends_with(".lock")
        && !lower.ends_with(".log")
        && !lower.contains(".log.")
        && !lower.ends_with(".cache")
        && !lower.ends_with(".tmp")
        && lower != ".ds_store"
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
            // World data is opaque: preserve mod-specific folders inside saves.
            let in_save = depth > 0
                && path
                    .ancestors()
                    .nth(depth - 1)
                    .is_some_and(|dir| dir.ends_with("saves"));
            let mut children = fs::read_dir(&path)?.collect::<io::Result<Vec<_>>>()?;
            children.sort_unstable_by_key(|entry| entry.file_name());
            for entry in children {
                let name = entry.file_name();
                let name = name
                    .to_str()
                    .ok_or_else(|| io::Error::other("Invalid instance filename"))?;
                if (if in_save {
                    name == "session.lock"
                } else {
                    !selected(name, depth, contents)
                }) || (depth == 1
                    && path.ends_with("assets")
                    && matches!(
                        name,
                        "objects" | "indexes" | "virtual" | "log_configs" | "skins"
                    ))
                {
                    continue;
                }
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

    fn copy(&self, game: &Path, destination: &Path) -> io::Result<()> {
        for (path, stamp) in &self.entries {
            let relative = path.strip_prefix(game).map_err(io::Error::other)?;
            if stamp.directory {
                stamp.verify(path)?;
                if !relative.as_os_str().is_empty() {
                    fs::create_dir(destination.join(relative))?;
                }
            } else {
                stamp.copy(path, File::create_new(destination.join(relative))?)?;
            }
        }
        Ok(())
    }

    fn verify(&self) -> io::Result<()> {
        // Recheck earlier files too; the directory stamps catch additions and removals.
        for (path, stamp) in &self.entries {
            stamp.verify(path)?;
        }
        Ok(())
    }
}

#[derive(Hash)]
struct Prism {
    folder: Stamp,
    pack: Stamp,
    cfg: Stamp,
    game: PathBuf,
    tree: Tree,
    name: String,
    version: String,
    fabric: bool,
    memory: Option<u32>,
}

impl Prism {
    fn read(source: &Path) -> io::Result<Self> {
        let folder = Stamp::directory(source)?;
        let (json, pack) = descriptor(&source.join("mmc-pack.json"))?;
        let (version, fabric) = components(&json)?;
        let (settings, cfg) = descriptor(&source.join("instance.cfg"))?;
        let name = instance_name(&settings)?;
        let hidden = source.join(".minecraft");
        let plain = source.join("minecraft");
        let game = match (hidden.try_exists()?, plain.try_exists()?) {
            (true, false) => hidden,
            (false, true) => plain,
            _ => {
                return Err(io::Error::other(
                    "Select an instance with one Minecraft directory",
                ));
            }
        };
        Stamp::directory(&game)?;
        let tree = Tree::scan(&game, Contents::Instance)?;
        let setting = |key: &str| {
            settings
                .lines()
                .filter_map(|l| l.split_once('='))
                .find(|(k, _)| k.trim() == key)
                .map(|(_, v)| v.trim())
        };
        let memory = if setting("OverrideMemory") == Some("true") {
            setting("MaxMemAlloc")
                .and_then(|s| s.parse().ok())
                .filter(|m| (1024..=32768).contains(m))
        } else {
            None
        };
        Ok(Self {
            folder,
            pack,
            cfg,
            game,
            tree,
            name,
            version,
            fabric,
            memory,
        })
    }

    fn fingerprint(&self) -> u64 {
        let mut hash = DefaultHasher::new();
        self.hash(&mut hash);
        hash.finish()
    }

    fn verify(&self, source: &Path) -> io::Result<()> {
        self.folder.verify(source)?;
        self.pack.verify(&source.join("mmc-pack.json"))?;
        self.cfg.verify(&source.join("instance.cfg"))
    }
}

pub fn inspect(source: &Path) -> Result<Review, String> {
    let source = source_path(source).map_err(message)?;
    let prism = Prism::read(&source).map_err(message)?;
    prism.verify(&source).map_err(message)?;
    Ok(Review {
        fingerprint: prism.fingerprint().to_string(),
        name: prism.name,
        version: prism.version,
        fabric: prism.fabric,
        files: prism.tree.files,
        bytes: prism.tree.bytes,
        loader: if prism.fabric {
            FABRIC_VERSION.into()
        } else {
            String::new()
        },
    })
}

fn message(error: io::Error) -> String {
    error.to_string()
}

fn source_path(path: &Path) -> io::Result<PathBuf> {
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

pub fn import(root: &Path, source: &Path, name: String, review: &str) -> Result<Instance, String> {
    let source = source_path(source).map_err(message)?;
    separate(&source, root).map_err(message)?;
    let prism = Prism::read(&source).map_err(message)?;
    if prism.fingerprint().to_string() != review {
        return Err(CHANGED.into());
    }
    directory(root).map_err(message)?;
    let games = runtime::games_root(root)?;
    separate(&source, &games).map_err(message)?;
    let memory = prism
        .memory
        .unwrap_or(crate::preferences::load(root)?.memory_mb);
    publish(
        root,
        &games,
        &prism.game,
        &prism.tree,
        None,
        |stage| {
            library::create_with_memory(
                stage,
                name,
                prism.version.clone(),
                if prism.fabric {
                    crate::library::Loader::Fabric("0.20.1".into())
                } else {
                    crate::library::Loader::Vanilla
                },
                memory,
            )
        },
        || prism.verify(&source),
    )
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
    let (game, _lock) = locked_game(root, id)?;
    let original = runtime::instance(root, id)?;
    let tree = Tree::scan(&game, Contents::Instance).map_err(message)?;
    let image = cover(root, id).map_err(message)?;
    publish(
        root,
        game.parent().unwrap(),
        &game,
        &tree,
        image.as_ref(),
        |stage| {
            library::create_with_memory(
                stage,
                name,
                original.version.clone(),
                original.loader.clone(),
                original.memory_mb,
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

pub fn development(root: &Path, id: &str) -> Option<(String, Option<String>)> {
    if id.len() != 36 || uuid::Uuid::try_parse(id).is_err() {
        return None;
    }
    let dir = root.join("development");
    Stamp::directory(&dir).ok()?;
    let (json, _) = descriptor(&dir.join(format!("{id}.json"))).ok()?;
    let marker: Development = serde_json::from_str(&json).ok()?;
    if marker.id != id
        || marker.server.is_some_and(|server| !local_server(server))
        || !(3..=16).contains(&marker.player.len())
        || !marker
            .player
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_')
    {
        return None;
    }
    Some((marker.player.to_owned(), marker.server.map(str::to_owned)))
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
    let tree = Tree::scan(&source, Contents::Development).map_err(message)?;
    let instances = root.join("instances");
    let stage = tempfile::tempdir_in(&instances).map_err(message)?;
    let mut rows = Vec::with_capacity(count as usize);
    let mut guards = Vec::with_capacity(count as usize);
    for slot in 1..=count {
        let player = format!("Dev{slot}{:012x}", rand::random::<u64>() >> 16);
        let row = library::create_with_memory(
            stage.path(),
            player,
            original.version.clone(),
            original.loader.clone(),
            memory,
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
    let identity = development(root, id).ok_or("Not a development instance")?;
    let (game, _lock) = locked_game(root, id)?;
    if runtime::instance(root, id)?.name != identity.0 {
        return Err("Development player does not match instance".into());
    }
    let dir = root.join("development");
    separate(game.parent().unwrap(), &dir).map_err(message)?;
    let reports = Tree::scan(&game, Contents::Reports).map_err(message)?;
    let archive = if reports.entries.len() > 1 {
        Some(stage_game(&dir, id, &game, &reports).map_err(message)?)
    } else {
        None
    };
    reports.verify().map_err(message)?;
    if development(root, id) != Some(identity) || runtime::games_root(root)?.join(id) != game {
        return Err(CHANGED.into());
    }
    // Stop new launches before deleting the locked game. Keep the marker until
    // its game is gone, and never delete diagnostics before securing a copy.
    let filename = format!("{id}.json");
    fs::remove_file(root.join("instances").join(&filename)).map_err(message)?;
    if let Some(archive) = archive {
        let _ = archive.keep();
    }
    fs::remove_dir_all(game).map_err(message)?;
    fs::remove_file(dir.join(filename)).map_err(message)
}

fn stage_game(games: &Path, id: &str, source: &Path, tree: &Tree) -> io::Result<TempDir> {
    // Reserve the exact UUID exclusively on the destination volume.
    let game = Builder::new().prefix(id).rand_bytes(0).tempdir_in(games)?;
    tree.copy(source, game.path())?;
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
        stamp.copy(path, output).map_err(message)?;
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
            "launcher.log",
            "runtime/libraries/shared.jar",
        ];
        let included = ["mods/test.jar", "config/test.json", "options.txt"];
        for path in excluded.into_iter().chain(included) {
            fs::create_dir_all(game.join(path).parent().unwrap()).unwrap();
            fs::write(game.join(path), "source").unwrap();
        }
        let rows = develop(root, &original.id, 4, 3072, Some("localhost:25565")).unwrap();
        assert_eq!(rows.len(), 4);
        let mut players = std::collections::HashSet::new();
        for row in &rows {
            assert_eq!(runtime::instance(root, &row.id).unwrap(), *row);
            assert_eq!(row.version, original.version);
            assert!(row.loader.supported_fabric().unwrap());
            assert_eq!(row.memory_mb, 3072);
            let (player, server) = development(root, &row.id).unwrap();
            assert_eq!(server.as_deref(), Some("localhost:25565"));
            assert!(player.len() <= 16 && players.insert(player));
            let copy = games.join(&row.id);
            for path in excluded {
                assert!(!copy.join(path).exists(), "{path}");
            }
            for path in included {
                assert_eq!(fs::read_to_string(copy.join(path)).unwrap(), "source");
                fs::write(copy.join(path), "changed").unwrap();
            }
        }
        for path in included.into_iter().chain(excluded) {
            assert_eq!(fs::read_to_string(game.join(path)).unwrap(), "source");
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
            assert_eq!(development(root, id), Some((row.name.clone(), None)));
            let valid = fs::read(&marker).unwrap();
            let mut malformed: serde_json::Value = serde_json::from_slice(&valid).unwrap();
            malformed.as_object_mut().unwrap().remove("server");
            fs::write(&marker, malformed.to_string()).unwrap();
            assert!(discard(root, id).is_err());
            fs::write(&marker, valid).unwrap();
            discard(root, id).unwrap();
            assert!(!game.exists());
            assert_eq!(fs::read(dir.join(id).join(world)).unwrap(), b"new world");
        }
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
        fs::copy(&marker, dir.join(format!("{}.json", original.id))).unwrap();
        assert!(discard(root, &original.id).is_err());
        let json = fs::read_to_string(&marker).unwrap();
        fs::write(&marker, json.replace("127.0.0.1", "remote.example")).unwrap();
        assert_eq!(development(root, id), None);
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
        assert!(development(root, id).is_some());
        assert_eq!(fs::read_to_string(private).unwrap(), "private");
        assert!(!root.join("development").join(id).exists());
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
