use crate::{library::Instance, world_index::scan, worlds};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::{self, File, Metadata},
    io::{self, ErrorKind, Read, Seek, SeekFrom, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;

const LEDGER: &str = ".world-trust.json";
const LOCK: &str = ".world-trust.lock";
const VERSION: u32 = 1;
const LIMIT: u64 = 8 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LevelFingerprint {
    identity: String,
    len: u64,
    sha256: String,
    datapacks: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct FileState {
    identity: String,
    len: u64,
    modified: i128,
    #[cfg(unix)]
    changed: (i64, i64),
}

impl FileState {
    fn new(file: &File, metadata: &Metadata) -> io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        Ok(Self {
            identity: file_identity(file, metadata)?,
            len: metadata.len(),
            modified: nanos(metadata.modified()?),
            #[cfg(unix)]
            changed: (metadata.ctime(), metadata.ctime_nsec()),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct WorldFingerprint {
    id: String,
    level: LevelFingerprint,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Grant {
    environment: String,
    level: LevelFingerprint,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct TrialReceipt {
    pub(crate) world_id: String,
    pub(crate) instance_id: String,
    environment: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ledger {
    version: u32,
    worlds: BTreeMap<String, Grant>,
    trials: BTreeMap<String, TrialReceipt>,
}

impl Default for Ledger {
    fn default() -> Self {
        Self {
            version: VERSION,
            worlds: BTreeMap::new(),
            trials: BTreeMap::new(),
        }
    }
}

fn nanos(time: SystemTime) -> i128 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(delta) => delta.as_nanos() as i128,
        Err(error) => -(error.duration().as_nanos() as i128),
    }
}

#[cfg(unix)]
fn file_identity(_: &File, metadata: &Metadata) -> io::Result<String> {
    use std::os::unix::fs::MetadataExt;
    Ok(format!("{:x}-{:x}", metadata.dev(), metadata.ino()))
}

#[cfg(windows)]
fn file_identity(file: &File, _: &Metadata) -> io::Result<String> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: The borrowed handle and output buffer remain valid for this call.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(format!(
        "{:x}-{:x}",
        info.dwVolumeSerialNumber,
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow)
    ))
}

#[cfg(not(any(unix, windows)))]
fn file_identity(_: &File, _: &Metadata) -> io::Result<String> {
    Err(io::Error::other("Cannot identify world files"))
}

fn read_hash(path: &Path, mut file: File) -> io::Result<(FileState, String)> {
    let before = FileState::new(&file, &file.metadata()?)?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    let after = FileState::new(&file, &file.metadata()?)?;
    if before != after {
        return Err(io::Error::other(format!(
            "File changed while reading: {}",
            path.display()
        )));
    }
    Ok((after, format!("{:x}", digest.finalize())))
}

fn hash_field(digest: &mut Sha256, value: &[u8]) {
    digest.update((value.len() as u64).to_be_bytes());
    digest.update(value);
}

struct ContentFile {
    key: String,
    state: FileState,
    sha256: String,
}

fn visit_content(
    root: &Path,
    path: &Path,
    prefix: &str,
    omit_disabled_jars: bool,
    hash: bool,
    output: &mut Vec<ContentFile>,
) -> io::Result<()> {
    let metadata = match worlds::metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound && path == root => return Ok(()),
        result => result?,
    };
    if !metadata.is_dir() {
        return Err(io::Error::other(format!(
            "Content root is not a directory: {}",
            path.display()
        )));
    }
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| io::Error::other("A content filename is not valid Unicode"))?;
        let child = entry.path();
        let relative = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}/{name}")
        };
        let metadata = if omit_disabled_jars {
            crate::preferences::checked_metadata(&child)?
        } else {
            worlds::metadata(&child)?
        };
        if metadata.is_dir() {
            visit_content(root, &child, &relative, omit_disabled_jars, hash, output)?;
        } else if metadata.is_file() {
            if omit_disabled_jars && name.to_ascii_lowercase().ends_with(".jar.disabled") {
                continue;
            }
            let file = if omit_disabled_jars {
                crate::swap::mod_source(&child)?
            } else {
                worlds::open_file(&child, false)?
            };
            let (state, sha256) = if hash {
                read_hash(&child, file)?
            } else {
                (FileState::new(&file, &file.metadata()?)?, String::new())
            };
            output.push(ContentFile {
                key: relative,
                state,
                sha256,
            });
        } else {
            return Err(io::Error::other(format!(
                "Unsupported content entry: {}",
                child.display()
            )));
        }
    }
    Ok(())
}

fn content_digest(roots: &[(&str, &Path, bool)]) -> Result<String, String> {
    let mut files = Vec::new();
    for (label, path, omit_disabled_jars) in roots {
        let start = files.len();
        visit_content(path, path, "", *omit_disabled_jars, true, &mut files)
            .map_err(|error| error.to_string())?;
        for file in &mut files[start..] {
            file.key.insert(0, '/');
            file.key.insert_str(0, label);
        }
    }
    files.sort_unstable_by(|left, right| left.key.cmp(&right.key));

    let mut current = Vec::new();
    for (label, path, omit_disabled_jars) in roots {
        let start = current.len();
        visit_content(path, path, "", *omit_disabled_jars, false, &mut current)
            .map_err(|error| error.to_string())?;
        for file in &mut current[start..] {
            file.key.insert(0, '/');
            file.key.insert_str(0, label);
        }
    }
    current.sort_unstable_by(|left, right| left.key.cmp(&right.key));
    if files.len() != current.len()
        || files
            .iter()
            .zip(&current)
            .any(|(before, after)| before.key != after.key || before.state != after.state)
    {
        return Err("Content changed while identifying the environment".into());
    }

    let mut digest = Sha256::new();
    hash_field(&mut digest, b"dimensions-content-tree-v1");
    for file in files {
        hash_field(&mut digest, file.key.as_bytes());
        hash_field(&mut digest, file.sha256.as_bytes());
    }
    Ok(format!("{:x}", digest.finalize()))
}

fn world_fingerprint(world: &Path) -> Result<WorldFingerprint, String> {
    let id = scan::world_id(world).map_err(|error| error.to_string())?;
    let path = world.join("level.dat");
    let (state, sha256) = worlds::open_file(&path, false)
        .and_then(|file| read_hash(&path, file))
        .map_err(|error| error.to_string())?;
    let datapacks = world.join("datapacks");
    let datapacks = content_digest(&[("datapacks", datapacks.as_path(), false)])?;
    Ok(WorldFingerprint {
        id,
        level: LevelFingerprint {
            identity: state.identity,
            len: state.len,
            sha256,
            datapacks,
        },
    })
}

/// Fingerprint the exact launch environment without creating game storage.
/// Enabled content is conservative: unclassified and extracted files count;
/// only the launcher's explicit `*.jar.disabled` convention is omitted.
pub fn environment(game: &Path, row: &Instance) -> Result<String, String> {
    environment_with_mods(game, game, row)
}

pub(crate) fn next_environment(game: &Path, row: &Instance) -> Result<String, String> {
    crate::mod_queue::effective(game, |desired| environment_with_mods(game, desired, row))
}

fn environment_with_mods(game: &Path, desired: &Path, row: &Instance) -> Result<String, String> {
    match worlds::metadata(game) {
        Err(error) if error.kind() == ErrorKind::NotFound => (),
        Err(error) => return Err(error.to_string()),
        Ok(metadata) if metadata.is_dir() => (),
        Ok(_) => return Err("Game root is not a directory".into()),
    }
    let mods = desired.join("mods");
    let kubejs = game.join("kubejs");
    let scripts = game.join("scripts");
    let defaultconfigs = game.join("defaultconfigs");
    let global_packs = game.join("global_packs");
    let openloader = game.join("openloader");
    let content = content_digest(&[
        ("mods", mods.as_path(), true),
        ("kubejs", kubejs.as_path(), false),
        ("scripts", scripts.as_path(), false),
        ("defaultconfigs", defaultconfigs.as_path(), false),
        ("global_packs", global_packs.as_path(), false),
        ("openloader", openloader.as_path(), false),
    ])?;
    let mut digest = Sha256::new();
    hash_field(&mut digest, b"dimensions-world-environment-v1");
    hash_field(&mut digest, row.version.as_bytes());
    hash_field(&mut digest, row.loader.name().as_bytes());
    hash_field(
        &mut digest,
        row.loader.version().unwrap_or_default().as_bytes(),
    );
    hash_field(&mut digest, content.as_bytes());
    Ok(format!("world-environment-v1:{:x}", digest.finalize()))
}

fn open_lock(root: &Path, create: bool) -> io::Result<File> {
    let path = root.join(LOCK);
    let result = File::options()
        .read(true)
        .write(true)
        .create_new(create)
        .open(&path);
    match result {
        Err(error) if create && error.kind() == ErrorKind::AlreadyExists => {
            if !worlds::metadata(&path)?.is_file() {
                return Err(io::Error::other("Invalid world trust lock"));
            }
            File::options().read(true).write(true).open(path)
        }
        result => result,
    }
}

fn load(root: &Path, missing: bool) -> Result<Ledger, String> {
    let path = root.join(LEDGER);
    let file = match worlds::open_file(&path, false) {
        Err(error) if missing && error.kind() == ErrorKind::NotFound => {
            return Ok(Ledger::default());
        }
        result => result.map_err(|error| error.to_string())?,
    };
    if file.metadata().map_err(|error| error.to_string())?.len() > LIMIT {
        return Err("World trust authority is too large".into());
    }
    let ledger: Ledger = serde_json::from_reader(file.take(LIMIT + 1))
        .map_err(|error| format!("Invalid world trust authority: {error}"))?;
    if ledger.version != VERSION {
        return Err(format!(
            "Unsupported world trust authority version: {}",
            ledger.version
        ));
    }
    Ok(ledger)
}

fn grants(ledger: &Ledger, world: &WorldFingerprint, environment: &str) -> bool {
    ledger
        .worlds
        .get(&world.id)
        .is_some_and(|grant| grant.environment == environment && grant.level == world.level)
}

/// Check several worlds against one immutable authority read and one shared
/// environment snapshot. A missing ledger returns false for every world.
pub fn permitted_many(
    root: &Path,
    worlds_to_check: &[&Path],
    environment: &str,
) -> Result<Vec<bool>, String> {
    match worlds::metadata(&root.join(LEDGER)) {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(vec![false; worlds_to_check.len()]);
        }
        Err(error) => return Err(error.to_string()),
        Ok(metadata) if !metadata.is_file() => return Err("Invalid world trust authority".into()),
        Ok(_) => (),
    }
    let lock = open_lock(root, false).map_err(|error| error.to_string())?;
    lock.lock_shared().map_err(|error| error.to_string())?;
    let ledger = load(root, false)?;
    worlds_to_check
        .iter()
        .map(|world| {
            let fingerprint = world_fingerprint(world)?;
            Ok(grants(&ledger, &fingerprint, environment))
        })
        .collect()
}

/// Return true only when this physical directory and its current level.dat were
/// explicitly admitted for this exact environment. A missing ledger is untrusted.
pub fn permitted(root: &Path, world: &Path, environment: &str) -> Result<bool, String> {
    permitted_many(root, &[world], environment).map(|mut allowed| allowed.pop().unwrap_or(false))
}

pub(crate) fn trial_token(
    world: &Path,
    environment: &str,
    target_instance: &str,
) -> Result<String, String> {
    let fingerprint = world_fingerprint(world)?;
    let mut digest = Sha256::new();
    hash_field(&mut digest, b"dimensions-world-trial-v1");
    hash_field(&mut digest, fingerprint.id.as_bytes());
    hash_field(&mut digest, fingerprint.level.identity.as_bytes());
    hash_field(&mut digest, &fingerprint.level.len.to_be_bytes());
    hash_field(&mut digest, fingerprint.level.sha256.as_bytes());
    hash_field(&mut digest, target_instance.as_bytes());
    hash_field(&mut digest, environment.as_bytes());
    Ok(format!("world-trial-v1:{:x}", digest.finalize()))
}

pub(crate) struct Authority {
    root: std::path::PathBuf,
    _lock: File,
    ledger: Ledger,
    staged: NamedTempFile,
}

impl Authority {
    /// Acquire the authority and prove an atomic replacement can be staged
    /// before a trial copy is published.
    pub(crate) fn prepare(root: &Path) -> Result<Self, String> {
        if !worlds::metadata(root)
            .map_err(|error| error.to_string())?
            .is_dir()
        {
            return Err("World trust root is not a directory".into());
        }
        let lock = open_lock(root, true).map_err(|error| error.to_string())?;
        lock.lock().map_err(|error| error.to_string())?;
        let ledger = load(root, true)?;
        let staged = NamedTempFile::new_in(root).map_err(|error| error.to_string())?;
        Ok(Self {
            root: root.to_path_buf(),
            _lock: lock,
            ledger,
            staged,
        })
    }

    pub(crate) fn trial(&self, token: &str) -> Option<&TrialReceipt> {
        self.ledger.trials.get(token)
    }

    pub(crate) fn permits(&self, world: &Path, environment: &str) -> Result<bool, String> {
        let fingerprint = world_fingerprint(world)?;
        Ok(grants(&self.ledger, &fingerprint, environment))
    }

    fn save(mut self) -> Result<(), String> {
        let file = self.staged.as_file_mut();
        file.set_len(0).map_err(|error| error.to_string())?;
        file.seek(SeekFrom::Start(0))
            .map_err(|error| error.to_string())?;
        serde_json::to_writer(&mut *file, &self.ledger).map_err(|error| error.to_string())?;
        file.write_all(b"\n").map_err(|error| error.to_string())?;
        if file.metadata().map_err(|error| error.to_string())?.len() > LIMIT {
            return Err("World trust authority is too large".into());
        }
        file.sync_all().map_err(|error| error.to_string())?;
        self.staged
            .persist(self.root.join(LEDGER))
            .map_err(|error| error.error.to_string())?;
        Ok(())
    }

    pub(crate) fn admit_trial(
        mut self,
        world: &Path,
        environment: &str,
        token: String,
        instance_id: String,
    ) -> Result<(), String> {
        let fingerprint = world_fingerprint(world)?;
        self.ledger.worlds.insert(
            fingerprint.id.clone(),
            Grant {
                environment: environment.into(),
                level: fingerprint.level,
            },
        );
        self.ledger.trials.insert(
            token,
            TrialReceipt {
                world_id: fingerprint.id,
                instance_id,
                environment: environment.into(),
            },
        );
        self.save()
    }

    fn admit_many(mut self, worlds: &[&Path], environment: &str) -> Result<(), String> {
        let fingerprints = worlds
            .iter()
            .map(|world| world_fingerprint(world))
            .collect::<Result<Vec<_>, _>>()?;
        for fingerprint in fingerprints {
            self.ledger.worlds.insert(
                fingerprint.id,
                Grant {
                    environment: environment.into(),
                    level: fingerprint.level,
                },
            );
        }
        self.save()
    }
}

/// Atomically admit safe new worlds or explicit trials using one authority
/// read and one environment snapshot.
pub fn admit_many(root: &Path, worlds: &[&Path], environment: &str) -> Result<(), String> {
    if worlds.is_empty() {
        return Ok(());
    }
    Authority::prepare(root)?.admit_many(worlds, environment)
}

/// Admit a safe new world or an explicitly selected trial at its current
/// physical identity and level.dat state.
#[cfg(test)]
pub fn admit(root: &Path, world: &Path, environment: &str) -> Result<(), String> {
    admit_many(root, &[world], environment)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{self, Loader};
    use std::fs;

    fn instance(root: &Path, version: &str, loader: Loader) -> Instance {
        library::create(
            &root.join("instances"),
            "Test".into(),
            version.into(),
            loader,
        )
        .unwrap()
    }

    fn world(root: &Path, name: &str, level: &[u8]) -> std::path::PathBuf {
        let path = root.join(name);
        fs::create_dir_all(&path).unwrap();
        fs::write(path.join("level.dat"), level).unwrap();
        path
    }

    #[test]
    fn environment_tracks_exact_runtime_and_enabled_mod_contents() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let game = root.join("game");
        fs::create_dir_all(game.join("mods")).unwrap();
        let current = instance(root, "1.21.4", Loader::Fabric("0.16.9".into()));
        let downgrade = instance(root, "1.20.1", Loader::Fabric("0.16.9".into()));
        let vanilla = instance(root, "1.21.4", Loader::Vanilla);

        fs::create_dir_all(game.join("mods/nested")).unwrap();
        fs::create_dir_all(game.join("kubejs/server_scripts")).unwrap();
        fs::create_dir_all(game.join("scripts")).unwrap();
        fs::create_dir_all(game.join("defaultconfigs")).unwrap();
        fs::create_dir_all(game.join("global_packs/required/data")).unwrap();
        fs::create_dir_all(game.join("openloader/data")).unwrap();
        fs::write(game.join("mods/example.jar"), b"first package").unwrap();
        fs::write(game.join("mods/nested/UPPER.JAR"), b"nested package").unwrap();
        fs::write(game.join("mods/extracted.class"), b"unclassified content").unwrap();
        fs::write(game.join("mods/ignored.JAR.DISABLED"), b"disabled").unwrap();
        fs::write(game.join("kubejs/server_scripts/start.js"), b"script").unwrap();
        fs::write(game.join("scripts/rules.zs"), b"rules").unwrap();
        fs::write(game.join("defaultconfigs/common.toml"), b"config").unwrap();
        fs::write(game.join("global_packs/required/data/pack.json"), b"pack").unwrap();
        fs::write(game.join("openloader/data/recipes.json"), b"recipes").unwrap();
        let first = environment(&game, &current).unwrap();
        assert_eq!(first, environment(&game, &current).unwrap());
        fs::write(game.join("mods/ignored.JAR.DISABLED"), b"still disabled").unwrap();
        assert_eq!(first, environment(&game, &current).unwrap());

        fs::write(game.join("mods/example.jar"), b"replacement package").unwrap();
        let replaced = environment(&game, &current).unwrap();
        assert_ne!(
            first, replaced,
            "same filename replacement must change trust"
        );
        fs::remove_file(game.join("mods/example.jar")).unwrap();
        let removed = environment(&game, &current).unwrap();
        assert_ne!(replaced, removed, "removing a mod must change trust");
        assert_ne!(removed, environment(&game, &downgrade).unwrap());
        assert_ne!(removed, environment(&game, &vanilla).unwrap());
    }

    #[test]
    fn only_the_admitted_physical_world_and_level_state_are_permitted() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let original = world(root, "original", b"safe current level");
        let replacement = world(root, "replacement", b"safe current level");
        let environment = "world-environment-v1:test";

        assert!(!permitted(root, &original, environment).unwrap());
        admit(root, &original, environment).unwrap();
        assert!(permitted(root, &original, environment).unwrap());
        assert!(!permitted(root, &original, "world-environment-v1:changed").unwrap());
        assert!(!permitted(root, &replacement, environment).unwrap());

        let moved = root.join("moved");
        fs::rename(&original, &moved).unwrap();
        assert!(permitted(root, &moved, environment).unwrap());

        fs::write(moved.join("level.dat.new"), b"safe current level").unwrap();
        fs::rename(moved.join("level.dat.new"), moved.join("level.dat")).unwrap();
        assert!(
            !permitted(root, &moved, environment).unwrap(),
            "an external same-name level.dat replacement cannot inherit trust"
        );
        admit(root, &moved, environment).unwrap();
        fs::create_dir_all(moved.join("datapacks/pack/data")).unwrap();
        fs::write(moved.join("datapacks/pack/data/rules.json"), b"{}").unwrap();
        assert!(!permitted(root, &moved, environment).unwrap());
        admit(root, &moved, environment).unwrap();
        fs::write(moved.join("level.dat"), b"changed level contents").unwrap();
        assert!(!permitted(root, &moved, environment).unwrap());
    }

    #[test]
    fn batch_operations_share_one_environment_and_authority_snapshot() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let one = world(root, "one", b"one");
        let two = world(root, "two", b"two");
        let environment = "world-environment-v1:batch";
        assert_eq!(
            permitted_many(root, &[&one, &two], environment).unwrap(),
            [false, false]
        );
        admit_many(root, &[&one, &two], environment).unwrap();
        assert_eq!(
            permitted_many(root, &[&one, &two], environment).unwrap(),
            [true, true]
        );
        fs::write(two.join("level.dat"), b"changed").unwrap();
        assert_eq!(
            permitted_many(root, &[&one, &two], environment).unwrap(),
            [true, false]
        );
    }

    #[test]
    fn malformed_or_unknown_authority_never_grants_trust() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let save = world(root, "world", b"level");
        fs::write(
            root.join(LEDGER),
            br#"{"version":99,"worlds":{},"trials":{}}"#,
        )
        .unwrap();
        fs::write(root.join(LOCK), b"").unwrap();
        assert!(permitted(root, &save, "environment").is_err());
        assert!(admit(root, &save, "environment").is_err());
    }
}
