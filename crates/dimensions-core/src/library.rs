use std::{
    collections::HashSet,
    fs::{self, File},
    io,
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use uuid::Uuid;

pub mod branch;
mod groups;
mod icon;
mod launch;
mod pin;
pub(crate) mod settlement;
pub use groups::{edit_group, groups, organize};
pub use icon::{instance_icon_bytes, store_instance_icon};
pub use launch::{JavaSettings, LaunchSettings, save_java, save_launch};

pub(crate) const FABRIC_VERSION: &str = "0.20.1";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "version", try_from = "StoredLoader")]
pub enum Loader {
    Vanilla,
    Fabric(String),
    NeoForge(String),
    Forge(String),
    Quilt(String),
}

impl Loader {
    pub fn supported_fabric(&self) -> Result<bool, String> {
        let Some(version) = self.version() else {
            return Ok(false);
        };
        if matches!(self, Self::Fabric(_)) && crate::fabric::valid_loader(version) {
            return Ok(true);
        }
        Err(format!(
            "Unsupported loader for this operation: {} {version}.",
            self.name()
        ))
    }

    pub fn name(&self) -> &str {
        match self {
            Self::Vanilla => "Vanilla",
            Self::Fabric(_) => "Fabric",
            Self::NeoForge(_) => "NeoForge",
            Self::Forge(_) => "Forge",
            Self::Quilt(_) => "Quilt",
        }
    }

    pub fn version(&self) -> Option<&str> {
        match self {
            Self::Vanilla => None,
            Self::Fabric(v) | Self::NeoForge(v) | Self::Forge(v) | Self::Quilt(v) => Some(v),
        }
    }

    fn validate(&self) -> Result<(), String> {
        if let Some(version) = self.version()
            && (version.is_empty() || version.contains(char::is_whitespace))
        {
            return Err(format!("Invalid {} version", self.name()));
        }
        Ok(())
    }
}

// Require a version for every mod loader and forbid even a null version for Vanilla.
#[derive(Deserialize)]
#[serde(tag = "type", deny_unknown_fields)]
enum StoredLoader {
    Vanilla {},
    Fabric { version: String },
    NeoForge { version: String },
    Forge { version: String },
    Quilt { version: String },
}

impl TryFrom<StoredLoader> for Loader {
    type Error = String;

    fn try_from(stored: StoredLoader) -> Result<Self, Self::Error> {
        let loader = match stored {
            StoredLoader::Vanilla {} => Self::Vanilla,
            StoredLoader::Fabric { version } => Self::Fabric(version),
            StoredLoader::NeoForge { version } => Self::NeoForge(version),
            StoredLoader::Forge { version } => Self::Forge(version),
            StoredLoader::Quilt { version } => Self::Quilt(version),
        };
        loader.validate()?;
        Ok(loader)
    }
}

mod instance_loader {
    use super::{FABRIC_VERSION, Loader};
    use serde::{Deserialize, Deserializer, Serializer, de::Error};

    pub fn serialize<S: Serializer>(loader: &Loader, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_map([("loader", loader)])
    }

    // Missing fields default to None, but an explicit null must fail even if the
    // other field is valid.
    fn present<'de, D, T>(deserializer: D) -> Result<Option<T>, D::Error>
    where
        D: Deserializer<'de>,
        T: Deserialize<'de>,
    {
        T::deserialize(deserializer).map(Some)
    }

    #[derive(Deserialize)]
    struct Fields {
        #[serde(default, deserialize_with = "present")]
        loader: Option<Loader>,
        #[serde(default, deserialize_with = "present")]
        fabric: Option<bool>,
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Loader, D::Error> {
        let fields = Fields::deserialize(deserializer)?;
        match (fields.loader, fields.fabric) {
            (Some(loader), None) => Ok(loader),
            (None, Some(false)) => Ok(Loader::Vanilla),
            (None, Some(true)) => Ok(Loader::Fabric(FABRIC_VERSION.into())),
            (None, None) => Err(D::Error::missing_field("loader")),
            (Some(_), Some(_)) => Err(D::Error::custom("Instance has both loader and fabric")),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub version: String,
    #[serde(flatten, with = "instance_loader")]
    pub loader: Loader,
    #[serde(default)]
    pub archived: bool,
    #[serde(default = "default_memory_mb")]
    pub memory_mb: u32,
    #[serde(default, skip_serializing_if = "JavaSettings::inherited")]
    pub java: JavaSettings,
    #[serde(default)]
    pub launch: LaunchSettings,
    #[serde(
        rename = "development",
        default,
        skip_serializing_if = "std::ops::Not::not"
    )]
    pub(crate) legacy_player: bool,
    #[serde(default)]
    pub last_played: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) last_target: Option<PlayedTarget>,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub group: String,
    #[serde(default)]
    pub template: bool,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub game_navigation: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    branch: Option<branch::Link>,
}

fn default_memory_mb() -> u32 {
    2048
}

mod version;
pub use version::{
    RecoveryPreview, can_undo_version, change_version, restore_version_backup, undo_version,
    version_backups,
};

#[derive(Serialize, Deserialize)]
struct Record {
    #[serde(flatten)]
    instance: Instance,
    // Only the latest pin decision counts. Keep its order on unpin so an older
    // pin cannot reappear, and switching pins needs just one atomic replacement.
    #[serde(default)]
    pin_order: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous_profile: Option<version::Profile>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    settled_attempt: Option<settlement::Key>,
}

fn metadata(path: &Path) -> io::Result<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    let linked = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    if linked {
        return Err(io::Error::other("Link in instance library"));
    }
    Ok(meta)
}

fn check_root(root: &Path) -> io::Result<()> {
    if !metadata(root)?.is_dir() {
        return Err(io::Error::other("Not an instance directory"));
    }
    Ok(())
}

fn valid_id(id: &str) -> bool {
    id.len() == 36 && Uuid::try_parse(id).is_ok()
}

fn read_record(path: &Path, id: &str) -> Result<Record, String> {
    let bytes = fs::read(path).map_err(|e| format!("{id}: {e}"))?;
    let record: Record = serde_json::from_slice(&bytes).map_err(|e| format!("{id}: {e}"))?;
    if record.instance.id != id {
        return Err(format!("Instance ID does not match {id}.json"));
    }
    Ok(record)
}

fn load(root: &Path, id: &str) -> Result<Record, String> {
    if !valid_id(id) {
        return Err("Invalid instance ID".into());
    }
    check_root(root).map_err(|e| e.to_string())?;
    let path = root.join(format!("{id}.json"));
    if !metadata(&path).map_err(|e| e.to_string())?.is_file() {
        return Err("Not an instance file".into());
    }
    let mut record = read_record(&path, id)?;
    if record.instance.pinned && record.pin_order < pin::floor(root).map_err(|e| e.to_string())? {
        record.instance.pinned = false;
    }
    Ok(record)
}

// Removal also needs archived records, including while holding the library lock.
pub(crate) fn removal_instance(root: &Path, id: &str) -> Result<Instance, String> {
    Ok(load(root, id)?.instance)
}

fn scan(root: &Path, mut visit: impl FnMut(Record)) -> Result<(), String> {
    let pending = branch::pending_ids(root.parent().ok_or("Invalid instance directory")?)?;
    for entry in fs::read_dir(root).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let filename = entry.file_name();
        let Some(id) = filename.to_str().and_then(|s| s.strip_suffix(".json")) else {
            continue;
        };
        if !valid_id(id) || !entry.file_type().map_err(|e| e.to_string())?.is_file() {
            continue;
        }
        #[cfg(windows)]
        metadata(&entry.path()).map_err(|e| e.to_string())?;
        if !pending.contains(id) {
            visit(read_record(&entry.path(), id)?);
        }
    }
    Ok(())
}

pub fn list(root: &Path) -> Result<Vec<Instance>, String> {
    read_library(root, || read_list(root))
}

fn read_library<T>(
    root: &Path,
    read: impl Fn() -> Result<Vec<T>, String>,
) -> Result<Vec<T>, String> {
    match check_root(root) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    }
    shared(root, read)
}

pub(crate) fn lookup(root: &Path, id: &str) -> Result<Instance, String> {
    shared(root, || {
        let mut record = load(root, id)?;
        if record.instance.pinned {
            scan(root, |other| {
                if other.pin_order > record.pin_order {
                    record.instance.pinned = false;
                }
            })?;
        }
        Ok(record.instance)
    })
}

fn shared<T>(root: &Path, read: impl Fn() -> Result<T, String>) -> Result<T, String> {
    // A batch replaces several records under the same exclusive lock. Readers
    // must not observe a partial group, even during rollback. Don't create a lock
    // just to read an untouched library; detect its first writer after the scan.
    let path = root.join(".lock");
    if !lock_exists(&path).map_err(|e| e.to_string())? {
        let rows = read()?;
        if !lock_exists(&path).map_err(|e| e.to_string())? {
            return Ok(rows);
        }
    }
    let guard = File::open(path).map_err(|e| e.to_string())?;
    guard.lock_shared().map_err(|e| e.to_string())?;
    read()
}

fn read_list(root: &Path) -> Result<Vec<Instance>, String> {
    let mut instances = Vec::new();
    let mut latest = (pin::floor(root).map_err(|e| e.to_string())?, None);
    scan(root, |mut record| {
        let pinned = record.instance.pinned.then_some(instances.len());
        latest = latest.max((record.pin_order, pinned));
        record.instance.pinned = false;
        instances.push(record.instance);
    })?;
    if let Some(index) = latest.1 {
        instances[index].pinned = true;
    }
    // UUIDv7 sorts by creation time, independent of directory order or file edits.
    instances.sort_unstable_by(|a, b| b.id.cmp(&a.id));
    Ok(instances)
}

fn trim(value: &mut String) {
    value.truncate(value.trim_end().len());
    value.drain(..value.len() - value.trim_start().len());
}

fn settings(mut name: String, memory_mb: u32) -> Result<String, String> {
    trim(&mut name);
    if name.is_empty() || name.chars().nth(80).is_some() {
        return Err("Instance name must be 1–80 characters".into());
    }
    if !(1024..=32768).contains(&memory_mb) {
        return Err("Memory must be 1024–32768 MB".into());
    }
    Ok(name)
}

pub fn create(
    root: &Path,
    name: String,
    version: String,
    loader: Loader,
) -> Result<Instance, String> {
    create_with_memory(root, name, version, loader, default_memory_mb())
}

pub fn duplicate(root: &Path, id: &str, name: String) -> Result<Instance, String> {
    let source = load(root, id)?.instance;
    regular(root, &source)?;
    create_record(
        root,
        Creation::new(name, source.icon, None)?,
        source.version,
        source.loader,
        source.memory_mb,
        (source.java, source.launch),
    )
}

pub fn create_with_memory(
    root: &Path,
    name: String,
    version: String,
    loader: Loader,
    memory_mb: u32,
) -> Result<Instance, String> {
    create_with_layout(root, name, version, loader, memory_mb, None, None)
}

pub fn create_with_layout(
    root: &Path,
    name: String,
    version: String,
    loader: Loader,
    memory_mb: u32,
    icon: Option<String>,
    group: Option<String>,
) -> Result<Instance, String> {
    let target = Creation::new(name, icon, group)?;
    target.validate_icon(root.parent().ok_or("Invalid instance directory")?)?;
    create_record(root, target, version, loader, memory_mb, Default::default())
}

pub(crate) struct Creation {
    name: String,
    icon: Option<String>,
    group: String,
}

impl Creation {
    pub(crate) fn new(
        name: String,
        icon: Option<String>,
        group: Option<String>,
    ) -> Result<Self, String> {
        let mut group = group.unwrap_or_default();
        trim(&mut group);
        validate_group(&group)?;
        Ok(Self { name, icon, group })
    }

    pub(crate) fn validate_icon(&self, root: &Path) -> Result<(), String> {
        if let Some(key) = self.icon.as_deref() {
            if key.starts_with("custom:") {
                instance_icon_bytes(root, key)?;
            } else if !include_str!("../../../app/assets/instance_icons.txt")
                .lines()
                .any(|id| id == key)
            {
                return Err("Invalid instance icon".into());
            }
        }
        Ok(())
    }

    pub(crate) fn create(
        self,
        root: &Path,
        version: String,
        loader: Loader,
        memory_mb: u32,
    ) -> Result<Instance, String> {
        create_record(root, self, version, loader, memory_mb, Default::default())
    }
}

pub(crate) fn create_record(
    root: &Path,
    Creation { name, icon, group }: Creation,
    version: String,
    loader: Loader,
    memory_mb: u32,
    (java, launch): (JavaSettings, LaunchSettings),
) -> Result<Instance, String> {
    let name = settings(name, memory_mb)?;
    launch.validate(memory_mb)?;
    loader.validate()?;
    if !crate::manifest::supported_id(&version) {
        return Err(format!("Unsupported version: {version}"));
    }
    let instance = Instance {
        id: Uuid::now_v7().to_string(),
        name,
        version,
        loader,
        archived: false,
        memory_mb,
        java,
        launch,
        legacy_player: false,
        branch: None,
        last_played: 0,
        last_target: None,
        pinned: false,
        icon,
        group,
        template: false,
        game_navigation: false,
    };
    publish(root, &instance).map_err(|e| e.to_string())?;
    Ok(instance)
}

fn stage(root: &Path, value: &impl Serialize) -> io::Result<NamedTempFile> {
    let mut file = NamedTempFile::new_in(root)?;
    serde_json::to_writer(&mut file, value)?;
    file.as_file().sync_all()?;
    Ok(file)
}

fn publish(root: &Path, instance: &Instance) -> io::Result<()> {
    fs::create_dir_all(root)?;
    check_root(root)?;
    // Group membership must not change between a rename's scan and commit.
    let _lock = (!instance.group.is_empty())
        .then(|| edit_lock(root))
        .transpose()?;
    stage(root, instance)?.persist_noclobber(root.join(format!("{}.json", instance.id)))?;
    Ok(())
}

fn lock_exists(path: &Path) -> io::Result<bool> {
    match metadata(path) {
        Ok(meta) if meta.is_file() => Ok(true),
        Ok(_) => Err(io::Error::other("Not a library lock file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

// Preserve pin order and implicit groups before a record can leave the scan,
// without changing the reviewed record's hash.
pub(crate) fn lock(root: &Path) -> io::Result<File> {
    let guard = edit_lock(root)?;
    pin::checkpoint(root)?;
    groups::checkpoint(root)?;
    Ok(guard)
}

// Lock a stable file, not the JSON inode replaced by each edit. This also
// serializes pin ordering and prevents a launch from reverting a settings edit.
fn edit_lock(root: &Path) -> io::Result<File> {
    check_root(root)?;
    let path = root.join(".lock");
    lock_exists(&path)?;
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path)?;
    file.lock()?;
    Ok(file)
}

fn replace(root: &Path, path: &Path, record: &Record) -> io::Result<()> {
    stage(root, record)?.persist(path)?;
    Ok(())
}

fn regular(root: &Path, row: &Instance) -> Result<(), String> {
    branch::ensure_ready(root.parent().ok_or("Invalid instance directory")?, row)?;
    if crate::migration::legacy_player(root.parent().ok_or("Invalid instance directory")?, row)? {
        return Err("Select a regular instance".into());
    }
    Ok(())
}

fn change(
    root: &Path,
    id: &str,
    edit: impl FnOnce(&mut Record) -> Result<(), String>,
) -> Result<Instance, String> {
    let _lock = edit_lock(root).map_err(|e| e.to_string())?;
    let mut record = load(root, id)?;
    regular(root, &record.instance)?;
    edit(&mut record)?;
    replace(root, &root.join(format!("{id}.json")), &record).map_err(|e| e.to_string())?;
    Ok(record.instance)
}

pub fn update(
    root: &Path,
    id: &str,
    name: String,
    memory_mb: u32,
    archived: bool,
    pinned: bool,
) -> Result<Instance, String> {
    let name = settings(name, memory_mb)?;
    change(root, id, |record| {
        if pinned {
            record.pin_order = pin::next(root)?;
        }
        record.instance.launch.validate(memory_mb)?;
        record.instance.name = name;
        record.instance.memory_mb = memory_mb;
        record.instance.archived = archived;
        record.instance.pinned = pinned;
        Ok(())
    })
}

fn validate_group(group: &str) -> Result<(), String> {
    if group.chars().nth(80).is_some()
        || group.contains(char::is_control)
        || group.contains(['\u{2028}', '\u{2029}'])
    {
        return Err("Group names must be at most 80 characters on one line".into());
    }
    Ok(())
}

pub fn set_template(root: &Path, id: &str, value: bool) -> Result<(), String> {
    edit_selection(root, std::iter::once(id), |instances, mut rows| {
        if rows[0].instance.template == value {
            return Ok(());
        }
        rows[0].instance.template = value;
        write_batch(instances, &rows, None)
    })
}

pub fn set_game_navigation(
    root: &Path,
    id: &str,
    enabled: bool,
    compatible: impl FnOnce(&Instance) -> bool,
) -> Result<(), String> {
    edit_selection(root, std::iter::once(id), |instances, mut rows| {
        if enabled && !compatible(&rows[0].instance) {
            return Err("Game navigation is unavailable for this instance".into());
        }
        if rows[0].instance.game_navigation == enabled {
            return Ok(());
        }
        rows[0].instance.game_navigation = enabled;
        write_batch(instances, &rows, None)
    })
}

fn editable(root: &Path, row: &Instance) -> Result<(), String> {
    branch::ensure_ready(root, row)?;
    if row.archived || crate::migration::legacy_player(root, row)? {
        return Err("Select an active, regular instance".into());
    }
    Ok(())
}

fn games_directory(root: &Path) -> Result<std::path::PathBuf, String> {
    let configured = crate::preferences::load(root)?.games;
    Ok(if configured.is_empty() {
        root.join("games")
    } else {
        configured.into()
    })
}

fn edit_selection<'a>(
    root: &Path,
    ids: impl Iterator<Item = &'a str>,
    edit: impl FnOnce(&Path, Vec<Record>) -> Result<(), String>,
) -> Result<(), String> {
    let instances = root.join("instances");
    let games = games_directory(root)?;
    // Take game locks before the library lock, in the same order as a launch.
    // A metadata edit must not create a game directory or seed a runtime lock.
    let mut seen = HashSet::new();
    let mut targets = Vec::new();
    for id in ids {
        if !seen.insert(id) {
            continue;
        }
        editable(root, &load(&instances, id)?.instance)?;
        let guard = crate::migration::GameGuard::existing(root, &games, id)?;
        targets.push((id, guard));
    }
    let _lock = edit_lock(&instances).map_err(|e| e.to_string())?;
    let mut rows = Vec::with_capacity(targets.len());
    for (id, guard) in &targets {
        let record = load(&instances, id)?;
        editable(root, &record.instance)?;
        guard.verify().map_err(|e| e.to_string())?;
        rows.push(record);
    }
    edit(&instances, rows)
}

pub fn batch_archive(root: &Path, ids: &[String], archived: bool) -> Result<(), String> {
    if ids.is_empty() {
        return Ok(());
    }
    let _lock = edit_lock(root).map_err(|e| e.to_string())?;
    let mut seen = HashSet::new();
    let mut changes = Vec::new();
    for id in ids {
        if !seen.insert(id) {
            continue;
        }
        let mut record = load(root, id)?;
        regular(root, &record.instance)?;
        let instance = &mut record.instance;
        if instance.archived == archived && !(archived && instance.pinned) {
            continue;
        }
        instance.archived = archived;
        if archived {
            instance.pinned = false;
        }
        changes.push(record);
    }
    write_batch(root, &changes, None)
}

fn write_batch(
    root: &Path,
    changes: &[Record],
    names: Option<&groups::Names>,
) -> Result<(), String> {
    // Commit the registry last: if it fails the old registry is still intact,
    // and even a single member must be rolled back.
    let commit = || match names {
        Some(names) => groups::save(root, names).map_err(|e| e.to_string()),
        None => Ok(()),
    };
    if changes.is_empty() {
        return commit();
    }
    if let ([record], None) = (changes, names) {
        let path = root.join(format!("{}.json", record.instance.id));
        return replace(root, &path, record).map_err(|e| e.to_string());
    }
    // Replacements never modify the old inode. Keep it for byte-exact rollback
    // without needing to allocate disk space for another copy on failure.
    let backups = tempfile::tempdir_in(root).map_err(|e| e.to_string())?;
    let mut written = 0;
    let result = changes
        .iter()
        .try_for_each(|record| {
            let id = &record.instance.id;
            let path = root.join(format!("{id}.json"));
            let backup = backups.path().join(id);
            fs::hard_link(&path, backup)
                .and_then(|()| replace(root, &path, record))
                .map_err(|e| format!("{id}: {e}"))?;
            written += 1;
            Ok(())
        })
        .and_then(|()| commit());
    result.map_err(|mut message| {
        let mut failed = false;
        for previous in changes[..written].iter().rev() {
            let id = &previous.instance.id;
            let target = root.join(format!("{id}.json"));
            if let Err(e) = fs::rename(backups.path().join(id), target) {
                failed = true;
                message.push_str(&format!("; rollback of {id} failed: {e}"));
            }
        }
        if failed {
            message.push_str(&format!("; originals kept in {}", backups.keep().display()));
        }
        message
    })
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) enum PlayedTarget {
    World(String),
    Server { id: String, address: String },
}

pub fn played(root: &Path, id: &str) -> Result<(), String> {
    record_success(root, id, None)
}

pub(crate) fn record_success(
    root: &Path,
    id: &str,
    target: Option<PlayedTarget>,
) -> Result<(), String> {
    let completed_at = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis() as u64;
    settlement::record(
        root,
        id,
        settlement::Key {
            completed_at,
            attempt: uuid::Uuid::now_v7().to_string(),
        },
        target,
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loader_identity_round_trips_independently_of_launch_support() {
        assert_eq!(Loader::Vanilla.supported_fabric(), Ok(false));
        assert_eq!(Loader::Fabric("0.20.1".into()).supported_fabric(), Ok(true));
        for (loader, name, version) in [
            (Loader::Fabric("0.15.9".into()), "Fabric", "0.15.9"),
            (Loader::NeoForge("21.1.1".into()), "NeoForge", "21.1.1"),
            (Loader::Forge("52.0.1".into()), "Forge", "52.0.1"),
            (Loader::Quilt("0.20.1".into()), "Quilt", "0.20.1"),
        ] {
            assert_eq!(loader.name(), name);
            assert_eq!(loader.version(), Some(version));
            let error = loader.supported_fabric().unwrap_err();
            assert!(error.contains(name) && error.contains(version));
            let json = serde_json::to_value(&loader).unwrap();
            assert_eq!(json, serde_json::json!({"type": name, "version": version}));
            assert_eq!(serde_json::from_value::<Loader>(json).unwrap(), loader);
        }
    }

    #[test]
    fn legacy_flags_round_trip_as_tagged_loaders_only() {
        for (fabric, expected) in [
            (false, serde_json::json!({"type": "Vanilla"})),
            (
                true,
                serde_json::json!({"type": "Fabric", "version": "0.20.1"}),
            ),
        ] {
            let legacy = serde_json::json!({
                "id": "old", "name": "Old", "version": "26.3", "fabric": fabric
            });
            let instance: Instance = serde_json::from_value(legacy).unwrap();
            assert_eq!(instance.loader.supported_fabric(), Ok(fabric));
            let saved = serde_json::to_value(&instance).unwrap();
            assert_eq!(saved["loader"], expected);
            assert!(saved.get("fabric").is_none());
            assert_eq!(serde_json::from_value::<Instance>(saved).unwrap(), instance);
        }
    }

    #[test]
    fn rejects_missing_ambiguous_and_malformed_loader_fields() {
        for fields in [
            "",
            r#", "fabric": null"#,
            r#", "fabric": "true""#,
            r#", "fabric": true, "fabric": false"#,
            r#", "fabric": false, "loader": {"type":"Vanilla"}"#,
            r#", "fabric": true, "loader": null"#,
            r#", "fabric": null, "loader": {"type":"Vanilla"}"#,
            r#", "loader": true"#,
            r#", "loader": {"type":"Unknown"}"#,
            r#", "loader": {"type":"Vanilla","version":null}"#,
            r#", "loader": {"type":"Vanilla","version":"1"}"#,
            r#", "loader": {"type":"Fabric"}"#,
            r#", "loader": {"type":"Forge","version":42}"#,
            r#", "loader": {"type":"NeoForge","version":""}"#,
            r#", "loader": {"type":"Quilt","version":"  "}"#,
        ] {
            let json = format!(r#"{{"id":"old","name":"Old","version":"26.3"{fields}}}"#);
            assert!(serde_json::from_str::<Record>(&json).is_err(), "{json}");
        }
    }

    #[test]
    fn duplicate_names_round_trip_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        assert!(list(&root).unwrap().is_empty());
        let first = create(&root, "  Valley\n".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let fabric = Loader::Fabric("0.20.1".into());
        let second = create(&root, "Valley".into(), "26.4.1".into(), fabric).unwrap();
        assert_eq!(first.name, "Valley");
        assert_ne!(first.id, second.id);
        assert_eq!(list(&root).unwrap(), [second, first]);
    }

    #[test]
    fn creation_persists_only_valid_layouts() {
        let dir = tempfile::tempdir().unwrap();
        let root = &dir.path().join("instances");
        let create = |icon: &str, group: &str| {
            create_with_layout(
                root,
                "Game".into(),
                "26.3".into(),
                Loader::Vanilla,
                4096,
                Some(icon.into()),
                Some(group.into()),
            )
        };
        for icon in ["", "Grass", "grass ", "../stone", "pearl"] {
            assert!(create(icon, "Group").is_err());
        }
        for group in ["a\nb", "a\0b", "a\u{2028}b", "a\u{2029}b", &"界".repeat(81)] {
            assert!(create("grass", group).is_err());
        }
        assert!(!root.exists());
        let group = "界".repeat(80);
        for icon in include_str!("../../../app/assets/instance_icons.txt").lines() {
            let row = create(icon, &format!("  {group}  ")).unwrap();
            assert_eq!(row.icon.as_deref(), Some(icon));
            assert_eq!(row.group, group);
            assert_eq!(row.memory_mb, 4096);
            assert_eq!(load(root, &row.id).unwrap().instance, row);
        }
    }

    #[test]
    fn creation_validates_and_persists_memory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let custom = |mb| create_with_memory(root, "A".into(), "26.3".into(), Loader::Vanilla, mb);
        for mb in [1023, 32769] {
            assert!(custom(mb).is_err());
        }
        let low = custom(1024).unwrap();
        let high = custom(32768).unwrap();
        let default = create(root, "B".into(), "26.3".into(), Loader::Vanilla).unwrap();
        assert_eq!(low.memory_mb, 1024);
        assert_eq!(high.memory_mb, 32768);
        assert_eq!(default.memory_mb, 2048);
        assert_eq!(list(root).unwrap(), [default, high, low]);
    }

    #[test]
    fn releases_and_snapshots_keep_the_selected_fabric_version() {
        let dir = tempfile::tempdir().unwrap();
        for version in ["1.20.5", "25w02a", "26.1-snapshot-1", "26.4"] {
            let loader = Loader::Fabric("0.19.0".into());
            let row = create(dir.path(), "Game".into(), version.into(), loader.clone()).unwrap();
            let copy = duplicate(dir.path(), &row.id, "Copy".into()).unwrap();
            assert_eq!(copy.version, version);
            assert_eq!(copy.loader, loader);
            assert_eq!(copy.loader.supported_fabric(), Ok(true));
        }
    }

    #[test]
    fn validates_before_writing_and_counts_trimmed_characters() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        for name in [String::new(), " \t\n".into(), "界".repeat(81)] {
            assert!(create(&root, name, "26.3".into(), Loader::Vanilla).is_err());
        }
        for version in ["1.20.4-invalid", "26.1-snapshot-0", "../26.3"] {
            assert!(create(&root, "Valley".into(), version.into(), Loader::Vanilla).is_err());
        }
        let invalid = Loader::Fabric(String::new());
        assert!(create(&root, "Valley".into(), "26.3".into(), invalid).is_err());
        assert!(!root.exists());
        let name = "界".repeat(80);
        let instance = create(
            &root,
            format!(" {name} "),
            "1.21.11".into(),
            Loader::Vanilla,
        )
        .unwrap();
        assert_eq!(instance.name, name);
    }

    #[test]
    fn partial_writes_are_invisible_and_publication_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let pending = NamedTempFile::new_in(root).unwrap();
        fs::write(pending.path(), b"{").unwrap();
        let original = create(root, "Valley".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let collision = Instance {
            id: original.id.clone(),
            name: "Other".into(),
            version: "26.4.1".into(),
            loader: Loader::Fabric("0.20.1".into()),
            java: JavaSettings::default(),
            icon: None,
            group: String::new(),
            last_target: None,
            branch: None,
            ..original
        };
        assert_eq!(
            publish(root, &collision).unwrap_err().kind(),
            io::ErrorKind::AlreadyExists
        );
        assert_eq!(list(root).unwrap(), [original]);
    }

    #[test]
    fn legacy_settings_and_play_time_survive_edits() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let id = Uuid::now_v7().to_string();
        fs::write(
            root.join(format!("{id}.json")),
            format!(r#"{{"id":"{id}","name":"Old","version":"26.3","fabric":true}}"#),
        )
        .unwrap();
        let old = list(root).unwrap().pop().unwrap();
        assert_eq!((old.memory_mb, old.last_played), (2048, 0));
        assert!(!old.archived && !old.pinned && !old.game_navigation);
        assert!(old.group.is_empty() && !old.template);
        assert_eq!(old.icon, None);
        let now = || {
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_millis() as u64
        };
        let before = now();
        played(root, &id).unwrap();
        let after = now();
        let edited = update(root, &id, " New ".into(), 1024, true, true).unwrap();
        assert!((before..=after).contains(&edited.last_played));
        assert_eq!(edited.name, "New");
        assert_eq!(edited.memory_mb, 1024);
        assert!(edited.archived && edited.pinned);
        assert_eq!(edited.loader, Loader::Fabric("0.20.1".into()));
        assert!(
            !fs::read_to_string(root.join(format!("{id}.json")))
                .unwrap()
                .contains("game_navigation")
        );
        for (name, memory) in [(" ", 2048), ("Bad", 1023), ("Bad", 32769)] {
            assert!(update(root, &id, name.into(), memory, false, false).is_err());
        }
        assert_eq!(list(root).unwrap(), [edited]);
    }

    #[test]
    fn game_navigation_is_opt_in_and_copies_never_inherit_it() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let instances = root.join("instances");
        let source = create(
            &instances,
            "A".into(),
            "1.21.11".into(),
            Loader::Fabric("0.20.1".into()),
        )
        .unwrap();
        fs::create_dir_all(root.join("games").join(&source.id)).unwrap();

        set_game_navigation(root, &source.id, true, |_| true).unwrap();
        assert!(
            load(&instances, &source.id)
                .unwrap()
                .instance
                .game_navigation
        );
        let duplicate = crate::migration::duplicate(root, &source.id, "B".into()).unwrap();
        assert!(!duplicate.game_navigation);

        set_template(root, &source.id, true).unwrap();
        let template_copy = crate::migration::from_template(root, &source.id, "C".into()).unwrap();
        assert!(!template_copy.game_navigation);
        set_game_navigation(root, &source.id, false, |_| false).unwrap();
        assert!(
            !load(&instances, &source.id)
                .unwrap()
                .instance
                .game_navigation
        );
    }

    #[test]
    fn game_navigation_reuses_instance_edit_constraints() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let instances = root.join("instances");
        let row = create(&instances, "A".into(), "1.21.11".into(), Loader::Vanilla).unwrap();
        fs::create_dir_all(root.join("games").join(&row.id)).unwrap();
        assert!(set_game_navigation(root, &row.id, true, |_| false).is_err());
        batch_archive(&instances, std::slice::from_ref(&row.id), true).unwrap();
        assert!(set_game_navigation(root, &row.id, true, |_| true).is_err());
    }

    #[test]
    fn groups_and_template_flags_survive_edits_archiving_and_restore() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("instances");
        let a = create(&dir, "A".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let b = create(&dir, "B".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let ids = [a.id.clone(), b.id.clone(), a.id.clone()];
        let group = "界".repeat(80);
        organize(root, &ids, &format!("  {group}  ")).unwrap();
        set_template(root, &a.id, true).unwrap();
        update(&dir, &a.id, "Renamed".into(), 4096, false, true).unwrap();
        played(&dir, &a.id).unwrap();
        let rows = list(&dir).unwrap();
        assert!(rows.iter().all(|r| r.group == group));
        assert!(!rows[0].template && rows[1].template && rows[1].pinned);
        assert!(rows[1].last_played > 0);
        organize(root, &ids, "  合作 服务器  ").unwrap();
        batch_archive(&dir, &ids, true).unwrap();
        let archived = list(&dir).unwrap();
        assert!(
            archived
                .iter()
                .all(|r| r.archived && r.group == "合作 服务器")
        );
        assert!(archived[1].template && !archived[1].pinned);
        assert!(set_template(root, &a.id, false).is_err());
        assert!(organize(root, &ids, "").is_err());
        assert_eq!(list(&dir).unwrap(), archived);
        batch_archive(&dir, &ids, false).unwrap();
        organize(root, &ids[..1], " \t ").unwrap();
        set_template(root, &a.id, false).unwrap();
        let rows = list(&dir).unwrap();
        assert!(rows[1].group.is_empty() && !rows[1].template);
        assert_eq!(rows[0].group, "合作 服务器");
        assert_eq!(rows[1].memory_mb, 4096);
        assert_eq!(rows[1].last_played, archived[1].last_played);
        assert!(!root.join("games").exists());
    }

    #[test]
    fn invalid_group_or_unavailable_member_leaves_the_entire_selection_unchanged() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("instances");
        let a = create(&dir, "A".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let b = create(&dir, "B".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let ids = [a.id.clone(), b.id.clone()];
        organize(root, &ids, "First").unwrap();
        let before = list(&dir).unwrap();
        for invalid in ["a\nb", "a\0b", "a\u{2028}b", &"界".repeat(81)] {
            assert!(organize(root, &ids, invalid).is_err());
        }
        let unknown = Uuid::now_v7().to_string();
        let orphan = root.join("games").join(&unknown);
        fs::create_dir_all(&orphan).unwrap();
        for bad in ["../other".to_string(), unknown] {
            assert!(set_template(root, &bad, true).is_err());
            assert!(organize(root, &[a.id.clone(), bad], "Second").is_err());
        }
        assert!(fs::read_dir(orphan).unwrap().next().is_none());
        let lock = crate::runtime::instance_lock(root, &b.id).unwrap();
        assert!(organize(root, &ids, "Second").is_err());
        assert!(set_template(root, &b.id, true).is_err());
        drop(lock);
        let markers = root.join("development");
        fs::create_dir(&markers).unwrap();
        fs::write(markers.join(format!("{}.json", b.id)), "{").unwrap();
        assert!(organize(root, &ids, "").is_err());
        assert!(set_template(root, &b.id, true).is_err());
        assert_eq!(list(&dir).unwrap(), before);
    }

    #[test]
    fn switching_then_clearing_a_pin_does_not_restore_an_old_pin() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = create(root, "A".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let b = create(root, "B".into(), "26.3".into(), Loader::Vanilla).unwrap();
        update(root, &b.id, "B".into(), 2048, false, true).unwrap();
        update(root, &a.id, "A".into(), 2048, false, true).unwrap();
        played(root, &b.id).unwrap();
        let rows = list(root).unwrap();
        assert!(!rows[0].pinned && rows[1].pinned);
        update(root, &a.id, "A".into(), 2048, false, false).unwrap();
        assert!(list(root).unwrap().iter().all(|row| !row.pinned));
    }

    #[test]
    fn batch_archive_clears_the_pin_without_reviving_an_older_one() {
        let dir = tempfile::tempdir().unwrap();
        let root = &dir.path().join("instances");
        let a = create(root, "A".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let b = create(
            root,
            "B".into(),
            "26.3".into(),
            Loader::Fabric("0.20.1".into()),
        )
        .unwrap();
        let c = create(root, "C".into(), "26.3".into(), Loader::Vanilla).unwrap();
        update(root, &a.id, "A".into(), 2048, false, true).unwrap();
        let b = update(root, &b.id, "B".into(), 4096, false, true).unwrap();
        played(root, &b.id).unwrap();
        let mut expected = list(root).unwrap();
        let ids = [b.id.clone(), c.id, b.id];
        batch_archive(root, &ids, true).unwrap();
        for row in &mut expected[..2] {
            row.archived = true;
            row.pinned = false;
        }
        assert_eq!(list(root).unwrap(), expected);
        let receipt = remove(dir.path(), &ids[0]);
        let remaining = list(root).unwrap();
        assert_eq!(remaining.len(), 2);
        assert!(remaining.iter().all(|row| !row.pinned));
        crate::removal::restore(dir.path(), &receipt.removal_id).unwrap();
        assert_eq!(list(root).unwrap(), expected);
        batch_archive(root, &ids, false).unwrap();
        for row in &mut expected[..2] {
            row.archived = false;
        }
        assert_eq!(list(root).unwrap(), expected);
        expected[2] = update(root, &a.id, a.name, 2048, false, true).unwrap();
        assert_eq!(list(root).unwrap(), expected);
    }

    fn remove(root: &Path, id: &str) -> crate::removal::Receipt {
        let plan = crate::removal::preview(root, id, None).unwrap();
        crate::removal::confirm(root, id, None, &plan.fingerprint, &[]).unwrap()
    }

    #[test]
    fn removal_preserves_legacy_pin_order_even_when_repinning_before_restore() {
        let dir = tempfile::tempdir().unwrap();
        let root = &dir.path().join("instances");
        fs::create_dir(root).unwrap();
        let a = Uuid::now_v7().to_string();
        let b = Uuid::now_v7().to_string();
        fs::write(
            root.join(format!("{a}.json")),
            format!(r#"{{"id":"{a}","name":"A","version":"26.3","fabric":false,"pinned":true}}"#),
        )
        .unwrap();
        assert!(list(root).unwrap()[0].pinned);
        let archived = serde_json::json!({
            "id": b, "name": "B", "version": "26.3", "fabric": false,
            "archived": true, "pinned": true, "pin_order": 9, "group": "Old"
        });
        let path = root.join(format!("{b}.json"));
        fs::write(&path, archived.to_string()).unwrap();
        assert_eq!(groups(root).unwrap(), ["Old"]);
        let receipt = remove(dir.path(), &b);
        assert_eq!(groups(root).unwrap(), ["Old"]);
        assert!(!list(root).unwrap()[0].pinned);
        let pinned = update(root, &a, "A".into(), 2048, false, true).unwrap();
        crate::removal::restore(dir.path(), &receipt.removal_id).unwrap();
        assert_eq!(fs::read_to_string(path).unwrap(), archived.to_string());
        let rows = list(root).unwrap();
        assert!(!rows[0].pinned && rows[0].archived);
        assert_eq!(rows[1], pinned);
        update(root, &a, "A".into(), 2048, false, false).unwrap();
        assert!(list(root).unwrap().iter().all(|row| !row.pinned));
    }

    #[test]
    fn invalid_pin_checkpoint_blocks_removal_without_hiding_the_record() {
        let dir = tempfile::tempdir().unwrap();
        let root = &dir.path().join("instances");
        let row = create(root, "A".into(), "26.3".into(), Loader::Vanilla).unwrap();
        update(root, &row.id, row.name, 2048, false, true).unwrap();
        batch_archive(root, std::slice::from_ref(&row.id), true).unwrap();
        let plan = crate::removal::preview(dir.path(), &row.id, None).unwrap();
        fs::create_dir(root.join(".pin-order")).unwrap();
        assert!(
            crate::removal::confirm(dir.path(), &row.id, None, &plan.fingerprint, &[]).is_err()
        );
        assert!(root.join(format!("{}.json", row.id)).is_file());
        assert!(crate::removal::removed(dir.path()).unwrap().is_empty());
    }

    #[test]
    fn batch_rejects_invalid_or_missing_later_ids_without_replacing_earlier_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let row = create(root, "A".into(), "26.3".into(), Loader::Vanilla).unwrap();
        for bad in ["../bad".into(), Uuid::now_v7().to_string()] {
            assert!(batch_archive(root, &[row.id.clone(), bad], true).is_err());
        }
        assert_eq!(list(root).unwrap(), [row]);
    }

    #[test]
    fn failed_batch_write_restores_the_original_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = create(root, "A".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let b = create(root, "B".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let path = root.join(format!("{}.json", a.id));
        let original = fs::read(&path).unwrap();
        let mut changes = [load(root, &a.id).unwrap(), load(root, &b.id).unwrap()];
        for record in &mut changes {
            record.instance.archived = true;
        }
        fs::remove_file(root.join(format!("{}.json", b.id))).unwrap();
        assert!(write_batch(root, &changes, None).is_err());
        assert_eq!(fs::read(path).unwrap(), original);
    }

    #[test]
    fn duplicate_copies_settings_but_not_history_or_game_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("instances");
        let loader = Loader::NeoForge("21.11.1-beta".into());
        let source = create(&root, "A".into(), "1.21.11".into(), loader.clone()).unwrap();
        let games = dir.path().join("games");
        fs::create_dir_all(games.join(&source.id)).unwrap();
        fs::write(games.join(&source.id).join("options.txt"), "custom").unwrap();
        update(&root, &source.id, "A".into(), 32768, true, true).unwrap();
        played(&root, &source.id).unwrap();
        let copy = duplicate(&root, &source.id, " B ".into()).unwrap();
        assert_ne!(copy.id, source.id);
        assert_eq!(copy.name, "B");
        assert_eq!(copy.version, source.version);
        assert_eq!(copy.loader, loader);
        assert!(!copy.pinned && !copy.archived);
        assert_eq!((copy.memory_mb, copy.last_played), (32768, 0));
        assert!(!games.join(&copy.id).exists());
        let rows = list(&root).unwrap();
        assert_eq!(rows[0], copy);
        assert!(rows[1].pinned && rows[1].archived && rows[1].last_played > 0);
    }

    fn rejects_target(root: &Path, id: &str) {
        assert!(batch_archive(root, &[id.to_owned()], true).is_err());
        assert!(played(root, id).is_err());
        assert!(update(root, id, "B".into(), 2048, false, false).is_err());
        assert!(duplicate(root, id, "Copy".into()).is_err());
    }

    #[test]
    fn paths_and_mismatched_ids_are_not_editable() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let row = create(root, "A".into(), "26.3".into(), Loader::Vanilla).unwrap();
        rejects_target(root, &format!("../{}", row.id));
        rejects_target(root, &format!("./{}", row.id));
        let other = Uuid::now_v7().to_string();
        fs::rename(
            root.join(format!("{}.json", row.id)),
            root.join(format!("{other}.json")),
        )
        .unwrap();
        rejects_target(root, &other);
        assert!(list(root).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn linked_records_and_roots_are_never_followed() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("source");
        let root = dir.path().join("instances");
        let row = create(&source, "A".into(), "26.3".into(), Loader::Vanilla).unwrap();
        let linked = dir.path().join("linked");
        symlink(&source, &linked).unwrap();
        assert!(list(&linked).is_err());
        assert!(create(&linked, "B".into(), "26.3".into(), Loader::Vanilla).is_err());
        rejects_target(&linked, &row.id);
        fs::create_dir(&root).unwrap();
        let file = format!("{}.json", row.id);
        symlink(source.join(&file), root.join(&file)).unwrap();
        assert!(list(&root).unwrap().is_empty());
        rejects_target(&root, &row.id);
        assert!(root.join(file).is_symlink());
        assert_eq!(list(&source).unwrap(), [row]);
    }
}
