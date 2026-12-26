use crate::{
    library::{self, Instance},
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
use tempfile::{Builder, TempPath};

const FABRIC: &str = "0.20.1";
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
                if component.version != FABRIC {
                    return Err(io::Error::other(format!(
                        "Unsupported Fabric Loader version: {}. Dimensions uses {FABRIC}.",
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

// The game directory also serves as Java's home. Never import its entire contents.
fn selected(name: &str, depth: usize) -> bool {
    if depth == 0 {
        return matches!(
            name,
            "saves"
                | "mods"
                | "config"
                | "defaultconfigs"
                | "resourcepacks"
                | "shaderpacks"
                | "screenshots"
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
                | "servers.dat"
                | "servers.dat_old"
                | "hotbar.nbt"
        );
    }
    let lower = name.to_ascii_lowercase();
    let stem = lower.trim_start_matches('.').split('.').next().unwrap();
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
    fn scan(game: &Path) -> io::Result<Self> {
        let mut tree = Self::default();
        tree.visit(game.to_owned(), 0)?;
        // Stable review identity and parents before children regardless of read_dir order.
        tree.entries.sort_unstable_by(|a, b| a.0.cmp(&b.0));
        Ok(tree)
    }

    fn visit(&mut self, path: PathBuf, depth: usize) -> io::Result<()> {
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
                    !selected(name, depth)
                }) || (depth == 1
                    && path.ends_with("assets")
                    && matches!(
                        name,
                        "objects" | "indexes" | "virtual" | "log_configs" | "skins"
                    ))
                {
                    continue;
                }
                self.visit(entry.path(), depth + 1)?;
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
        let tree = Tree::scan(&game)?;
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
            FABRIC.into()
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
            library::create_with_memory(stage, name, prism.version.clone(), prism.fabric, memory)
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

pub fn duplicate(root: &Path, id: &str, name: String) -> Result<Instance, String> {
    Stamp::directory(root).map_err(message)?;
    runtime::instance(root, id)?;
    let game = runtime::game_dir(root, id)?;
    Stamp::directory(&game).map_err(message)?;
    optional(&game.join("runtime.lock")).map_err(message)?;
    let _lock = runtime::instance_lock(root, id)?;
    let original = runtime::instance(root, id)?;
    let games = runtime::games_root(root)?;
    if game != games.join(id)
        || root
            .canonicalize()
            .map_err(message)?
            .starts_with(game.canonicalize().map_err(message)?)
    {
        return Err("Invalid source game directory".into());
    }
    let tree = Tree::scan(&game).map_err(message)?;
    let image = cover(root, id).map_err(message)?;
    publish(
        root,
        &games,
        &game,
        &tree,
        image.as_ref(),
        |stage| {
            library::create_with_memory(
                stage,
                name,
                original.version.clone(),
                original.fabric,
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
    let filename = format!("{}.json", instance.id);
    let record = TempPath::try_from_path(stage.path().join(&filename)).map_err(message)?;

    // Reserve the exact UUID exclusively, on the configured games volume. Both
    // guards roll back on every error until the record becomes visible.
    let mut builder = Builder::new();
    builder.prefix(&instance.id).rand_bytes(0);
    let game = builder.tempdir_in(games).map_err(message)?;
    tree.copy(source, game.path()).map_err(message)?;
    let mut copied_cover = None;
    if let Some((path, stamp)) = image {
        let file = builder.tempfile_in(root.join("covers")).map_err(message)?;
        let (output, guard) = file.into_parts();
        stamp.copy(path, output).map_err(message)?;
        copied_cover = Some(guard);
    }
    tree.verify().map_err(message)?;
    verify().map_err(message)?;
    if runtime::games_root(root)? != games {
        return Err("Game directory changed during copy".into());
    }
    record
        .persist_noclobber(instances.join(filename))
        .map_err(|e| e.error.to_string())?;
    let _ = game.keep();
    if let Some(mut guard) = copied_cover {
        guard.disable_cleanup(true);
    }
    Ok(instance)
}

#[cfg(test)]
mod tests {
    use super::*;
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
