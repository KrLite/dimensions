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

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Instance {
    pub id: String,
    pub name: String,
    pub version: String,
    pub fabric: bool,
    #[serde(default)]
    pub archived: bool,
    #[serde(default = "default_memory_mb")]
    pub memory_mb: u32,
    #[serde(default)]
    pub last_played: u64,
    #[serde(default)]
    pub pinned: bool,
}

fn default_memory_mb() -> u32 {
    2048
}

#[derive(Serialize, Deserialize)]
struct Record {
    #[serde(flatten)]
    instance: Instance,
    // Only the latest pin decision counts. Keep its order on unpin so an older
    // pin cannot reappear, and switching pins needs just one atomic replacement.
    #[serde(default)]
    pin_order: u64,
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
    read_record(&path, id)
}

fn scan(root: &Path, mut visit: impl FnMut(Record)) -> Result<(), String> {
    match check_root(root) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e.to_string()),
    }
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
        visit(read_record(&entry.path(), id)?);
    }
    Ok(())
}

pub fn list(root: &Path) -> Result<Vec<Instance>, String> {
    let mut instances = Vec::new();
    let mut latest = (0, None);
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

fn settings(mut name: String, memory_mb: u32) -> Result<String, String> {
    name.truncate(name.trim_end().len());
    name.drain(..name.len() - name.trim_start().len());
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
    fabric: bool,
) -> Result<Instance, String> {
    create_with_memory(root, name, version, fabric, default_memory_mb())
}

pub fn duplicate(root: &Path, id: &str, name: String) -> Result<Instance, String> {
    let source = load(root, id)?.instance;
    create_with_memory(root, name, source.version, source.fabric, source.memory_mb)
}

pub fn create_with_memory(
    root: &Path,
    name: String,
    version: String,
    fabric: bool,
    memory_mb: u32,
) -> Result<Instance, String> {
    let name = settings(name, memory_mb)?;
    if !matches!(version.as_str(), "26.4.1" | "26.3" | "1.21.11") {
        return Err(format!("Unsupported version: {version}"));
    }
    let instance = Instance {
        id: Uuid::now_v7().to_string(),
        name,
        version,
        fabric,
        archived: false,
        memory_mb,
        last_played: 0,
        pinned: false,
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
    stage(root, instance)?.persist_noclobber(root.join(format!("{}.json", instance.id)))?;
    Ok(())
}

// Lock a stable file, not the JSON inode replaced by each edit. This also
// serializes pin ordering and prevents a launch from reverting a settings edit.
fn lock(root: &Path) -> io::Result<File> {
    check_root(root)?;
    let path = root.join(".lock");
    match metadata(&path) {
        Ok(meta) if meta.is_file() => (),
        Ok(_) => return Err(io::Error::other("Not a library lock file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
    }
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

fn change(
    root: &Path,
    id: &str,
    edit: impl FnOnce(&mut Record) -> Result<(), String>,
) -> Result<Instance, String> {
    let _lock = lock(root).map_err(|e| e.to_string())?;
    let mut record = load(root, id)?;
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
            let mut newest = 0u64;
            scan(root, |other| newest = newest.max(other.pin_order))?;
            record.pin_order = newest.checked_add(1).ok_or("Pin order exhausted")?;
        }
        record.instance.name = name;
        record.instance.memory_mb = memory_mb;
        record.instance.archived = archived;
        record.instance.pinned = pinned;
        Ok(())
    })
}

pub fn batch_archive(root: &Path, ids: &[String], archived: bool) -> Result<(), String> {
    if ids.is_empty() {
        return Ok(());
    }
    let _lock = lock(root).map_err(|e| e.to_string())?;
    let mut seen = HashSet::new();
    let mut changes = Vec::new();
    for id in ids {
        if !seen.insert(id) {
            continue;
        }
        let mut record = load(root, id)?;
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
    write_batch(root, &changes)
}

fn write_batch(root: &Path, changes: &[Record]) -> Result<(), String> {
    if changes.is_empty() {
        return Ok(());
    }
    // Replacements never modify the old inode. Keep it for byte-exact rollback
    // without needing to allocate disk space for another copy on failure.
    let backups = tempfile::tempdir_in(root).map_err(|e| e.to_string())?;
    for (index, record) in changes.iter().enumerate() {
        let id = &record.instance.id;
        let path = root.join(format!("{id}.json"));
        let backup = backups.path().join(id);
        let result = fs::hard_link(&path, backup).and_then(|()| replace(root, &path, record));
        if let Err(error) = result {
            let mut message = format!("{id}: {error}");
            let mut failed = false;
            for previous in changes[..index].iter().rev() {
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
            return Err(message);
        }
    }
    Ok(())
}

pub fn played(root: &Path, id: &str) -> Result<(), String> {
    change(root, id, |record| {
        record.instance.last_played = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|e| e.to_string())?
            .as_millis() as u64;
        Ok(())
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicate_names_round_trip_newest_first() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        assert!(list(&root).unwrap().is_empty());
        let first = create(&root, "  Valley\n".into(), "26.3".into(), false).unwrap();
        let second = create(&root, "Valley".into(), "26.4.1".into(), true).unwrap();
        assert_eq!(first.name, "Valley");
        assert_ne!(first.id, second.id);
        assert_eq!(list(&root).unwrap(), [second, first]);
    }

    #[test]
    fn creation_validates_and_persists_memory() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let custom = |mb| create_with_memory(root, "A".into(), "26.3".into(), true, mb);
        for mb in [1023, 32769] {
            assert!(custom(mb).is_err());
        }
        let low = custom(1024).unwrap();
        let high = custom(32768).unwrap();
        let default = create(root, "B".into(), "26.3".into(), false).unwrap();
        assert_eq!(low.memory_mb, 1024);
        assert_eq!(high.memory_mb, 32768);
        assert_eq!(default.memory_mb, 2048);
        assert_eq!(list(root).unwrap(), [default, high, low]);
    }

    #[test]
    fn validates_before_writing_and_counts_trimmed_characters() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("library");
        for name in [String::new(), " \t\n".into(), "界".repeat(81)] {
            assert!(create(&root, name, "26.3".into(), false).is_err());
        }
        assert!(create(&root, "Valley".into(), "26.4".into(), false).is_err());
        assert!(!root.exists());
        let name = "界".repeat(80);
        let instance = create(&root, format!(" {name} "), "1.21.11".into(), false).unwrap();
        assert_eq!(instance.name, name);
    }

    #[test]
    fn partial_writes_are_invisible_and_publication_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let pending = NamedTempFile::new_in(root).unwrap();
        fs::write(pending.path(), b"{").unwrap();
        let original = create(root, "Valley".into(), "26.3".into(), false).unwrap();
        let collision = Instance {
            id: original.id.clone(),
            name: "Other".into(),
            version: "26.4.1".into(),
            fabric: true,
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
        assert!(!old.archived && !old.pinned);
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
        assert!(edited.archived && edited.pinned && edited.fabric);
        for (name, memory) in [(" ", 2048), ("Bad", 1023), ("Bad", 32769)] {
            assert!(update(root, &id, name.into(), memory, false, false).is_err());
        }
        assert_eq!(list(root).unwrap(), [edited]);
    }

    #[test]
    fn switching_then_clearing_a_pin_does_not_restore_an_old_pin() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = create(root, "A".into(), "26.3".into(), false).unwrap();
        let b = create(root, "B".into(), "26.3".into(), false).unwrap();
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
        let root = dir.path();
        let a = create(root, "A".into(), "26.3".into(), false).unwrap();
        let b = create(root, "B".into(), "26.3".into(), true).unwrap();
        let c = create(root, "C".into(), "26.3".into(), false).unwrap();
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
        batch_archive(root, &ids, false).unwrap();
        for row in &mut expected[..2] {
            row.archived = false;
        }
        assert_eq!(list(root).unwrap(), expected);
    }

    #[test]
    fn batch_rejects_invalid_or_missing_later_ids_without_replacing_earlier_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let row = create(root, "A".into(), "26.3".into(), false).unwrap();
        for bad in ["../bad".into(), Uuid::now_v7().to_string()] {
            assert!(batch_archive(root, &[row.id.clone(), bad], true).is_err());
        }
        assert_eq!(list(root).unwrap(), [row]);
    }

    #[test]
    fn failed_batch_write_restores_the_original_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let a = create(root, "A".into(), "26.3".into(), false).unwrap();
        let b = create(root, "B".into(), "26.3".into(), false).unwrap();
        let path = root.join(format!("{}.json", a.id));
        let original = fs::read(&path).unwrap();
        let mut changes = [load(root, &a.id).unwrap(), load(root, &b.id).unwrap()];
        for record in &mut changes {
            record.instance.archived = true;
        }
        fs::remove_file(root.join(format!("{}.json", b.id))).unwrap();
        assert!(write_batch(root, &changes).is_err());
        assert_eq!(fs::read(path).unwrap(), original);
    }

    #[test]
    fn duplicate_copies_settings_but_not_history_or_game_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("instances");
        let source = create(&root, "A".into(), "1.21.11".into(), true).unwrap();
        let games = dir.path().join("games");
        fs::create_dir_all(games.join(&source.id)).unwrap();
        fs::write(games.join(&source.id).join("options.txt"), "custom").unwrap();
        update(&root, &source.id, "A".into(), 32768, true, true).unwrap();
        played(&root, &source.id).unwrap();
        let copy = duplicate(&root, &source.id, " B ".into()).unwrap();
        assert_ne!(copy.id, source.id);
        assert_eq!(copy.name, "B");
        assert_eq!(copy.version, source.version);
        assert!(copy.fabric && !copy.pinned && !copy.archived);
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
        let row = create(root, "A".into(), "26.3".into(), false).unwrap();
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
        let row = create(&source, "A".into(), "26.3".into(), false).unwrap();
        let linked = dir.path().join("linked");
        symlink(&source, &linked).unwrap();
        assert!(list(&linked).is_err());
        assert!(create(&linked, "B".into(), "26.3".into(), false).is_err());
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
