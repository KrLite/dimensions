//! Persistent desired Mod sets for edits made while a game is active.
//!
//! The queue never grants permission to write a live game. `apply_locked` and
//! `recover_locked` require the caller to hold the instance's exclusive lock;
//! runtime integration is intentionally outside this module.

use crate::swap;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, ErrorKind, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const QUEUE: &str = ".dimensions-mod-queue";
const LOCK: &str = ".dimensions-mod-queue.lock";
const APPLIED: &str = ".dimensions-mod-queue.applied";
const DISCARDED: &str = ".dimensions-mod-queue.discarded";
const PLAN: &str = "plan";
const GAME: &str = "game";
const RECORD: &str = "record.json";
const APPLY: &str = "apply.json";
const PUBLISH: &str = "publish-mods";
const OLD: &str = "old-mods";
const RETIRE: &str = ".dimensions-mod-queue-retire.json";
const RETIRE_RECEIPT: &str = "retire.json";
const VERSION: u32 = 1;
const MAX_RECORD: u64 = 4 * 1024 * 1024;
const CHANGED: &str = "The live or staged Mod files changed. Refresh the pending changes.";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Entry {
    name: String,
    identity: swap::Identity,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Snapshot {
    present: bool,
    files: Vec<Entry>,
}

#[derive(Serialize, Deserialize)]
struct Record {
    version: u32,
    game: String,
    baseline: Snapshot,
    undo: Option<swap::Identity>,
}

#[derive(Serialize, Deserialize)]
struct Apply {
    version: u32,
    game: String,
    baseline: Snapshot,
    desired: Snapshot,
    baseline_undo: Option<swap::Identity>,
    desired_undo: Option<swap::Identity>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct Retire {
    version: u32,
    game: String,
    token: String,
    target: String,
    cleanup: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resolution {
    KeepPending,
    Discard,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ChangeKind {
    Added,
    Removed,
    Modified,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub name: String,
    pub kind: ChangeKind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Preview {
    pub changes: Vec<Change>,
    pub conflicts: Vec<Change>,
    pub conflicted: bool,
    pub fingerprint: String,
}

fn message(error: io::Error) -> String {
    error.to_string()
}

fn directory(path: &Path) -> io::Result<()> {
    let metadata = path.symlink_metadata()?;
    if metadata.is_symlink() || !metadata.is_dir() {
        return Err(io::Error::other(CHANGED));
    }
    Ok(())
}

fn regular(path: &Path) -> io::Result<fs::Metadata> {
    let metadata = path.symlink_metadata()?;
    if metadata.is_symlink() || !metadata.is_file() {
        return Err(io::Error::other(CHANGED));
    }
    Ok(metadata)
}

fn component(name: &str) -> io::Result<()> {
    if name.is_empty()
        || matches!(name, "." | "..")
        || name.contains(['/', '\\', ':', '\0'])
        || name.chars().any(char::is_control)
        || name.len() > 255
    {
        return Err(io::Error::other(CHANGED));
    }
    Ok(())
}

fn snapshot(game: &Path, exclusive: bool) -> io::Result<Snapshot> {
    snapshot_dir(&game.join("mods"), exclusive)
}

fn scan_entries(
    root: &Path,
    directory_path: &Path,
    exclusive: bool,
    entities: &mut BTreeSet<Vec<u8>>,
    files: &mut Vec<Entry>,
) -> io::Result<()> {
    for item in fs::read_dir(directory_path)? {
        let item = item?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| io::Error::other(CHANGED))?;
        component(&name)?;
        let path = item.path();
        let metadata = crate::preferences::checked_metadata(&path)?;
        if metadata.is_dir() {
            scan_entries(root, &path, exclusive, entities, files)?;
        } else if metadata.is_file() {
            let identity = swap::identity(&path)?;
            if exclusive {
                drop(swap::mod_source(&path)?);
                if !entities.insert(serde_json::to_vec(&identity)?) {
                    return Err(io::Error::other("Linked Mod files cannot be queued"));
                }
            }
            let name = path
                .strip_prefix(root)
                .map_err(|_| io::Error::other(CHANGED))?
                .to_str()
                .ok_or_else(|| io::Error::other(CHANGED))?
                .replace('\\', "/");
            files.push(Entry { name, identity });
        } else {
            return Err(io::Error::other(CHANGED));
        }
    }
    Ok(())
}

fn snapshot_dir(mods: &Path, exclusive: bool) -> io::Result<Snapshot> {
    match mods.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Ok(Snapshot {
                present: false,
                files: Vec::new(),
            });
        }
        Err(error) => return Err(error),
        Ok(metadata) if metadata.is_dir() && !metadata.is_symlink() => {}
        Ok(_) => return Err(io::Error::other(CHANGED)),
    }
    let mut files = Vec::new();
    let mut entities = BTreeSet::new();
    scan_entries(mods, mods, exclusive, &mut entities, &mut files)?;
    files.sort_unstable_by(|a, b| a.name.cmp(&b.name));
    Ok(Snapshot {
        present: true,
        files,
    })
}

fn same_contents(left: &Snapshot, right: &Snapshot) -> bool {
    let left = by_name(left);
    let right = by_name(right);
    left.len() == right.len()
        && left
            .iter()
            .all(|(name, entry)| semantic(Some(entry), right.get(name).copied()))
}

fn semantic(entry: Option<&Entry>, other: Option<&Entry>) -> bool {
    match (entry, other) {
        (None, None) => true,
        (Some(a), Some(b)) => a.identity.same_content(&b.identity),
        _ => false,
    }
}

fn by_name(snapshot: &Snapshot) -> BTreeMap<&str, &Entry> {
    snapshot
        .files
        .iter()
        .map(|entry| (entry.name.as_str(), entry))
        .collect()
}

fn changes(before: &Snapshot, after: &Snapshot, physical: bool) -> Vec<Change> {
    let before = by_name(before);
    let after = by_name(after);
    before
        .keys()
        .chain(after.keys())
        .copied()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter_map(|name| {
            let old = before.get(name).copied();
            let new = after.get(name).copied();
            let same = if physical {
                old.map(|entry| &entry.identity) == new.map(|entry| &entry.identity)
            } else {
                semantic(old, new)
            };
            (!same).then(|| Change {
                name: name.to_owned(),
                kind: match (old, new) {
                    (None, Some(_)) => ChangeKind::Added,
                    (Some(_), None) => ChangeKind::Removed,
                    (Some(_), Some(_)) => ChangeKind::Modified,
                    (None, None) => unreachable!(),
                },
            })
        })
        .collect()
}

fn lock(game: &Path) -> io::Result<File> {
    directory(game)?;
    let file = File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(game.join(LOCK))?;
    file.lock()?;
    Ok(file)
}

fn queue(game: &Path) -> PathBuf {
    game.join(QUEUE)
}

fn plan(game: &Path) -> PathBuf {
    queue(game).join(PLAN)
}

fn staged(game: &Path) -> PathBuf {
    plan(game).join(GAME)
}

fn sync(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn write_json(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let parent = path.parent().ok_or_else(|| io::Error::other(CHANGED))?;
    let mut temp = NamedTempFile::new_in(parent)?;
    serde_json::to_writer(temp.as_file_mut(), value)?;
    temp.as_file().sync_all()?;
    temp.persist(path).map_err(|error| error.error)?;
    sync(parent)
}

fn read_json<T: for<'de> Deserialize<'de>>(path: &Path) -> io::Result<T> {
    let metadata = regular(path)?;
    if metadata.len() > MAX_RECORD {
        return Err(io::Error::other(CHANGED));
    }
    serde_json::from_reader(File::open(path)?.take(MAX_RECORD)).map_err(io::Error::other)
}

fn copy_file(source: &Path, destination: &Path, expected: &swap::Identity) -> io::Result<()> {
    if swap::identity(source)? != *expected {
        return Err(io::Error::other(CHANGED));
    }
    let parent = destination
        .parent()
        .ok_or_else(|| io::Error::other(CHANGED))?;
    fs::create_dir_all(parent)?;
    directory(parent)?;
    let mut temp = NamedTempFile::new_in(parent)?;
    let mut input = File::open(source)?;
    io::copy(&mut input, temp.as_file_mut())?;
    temp.as_file().sync_all()?;
    if swap::identity(source)? != *expected {
        return Err(io::Error::other(CHANGED));
    }
    temp.persist(destination).map_err(|error| error.error)?;
    Ok(())
}

fn copy_tree(source: &Path, destination: &Path) -> io::Result<()> {
    directory(source)?;
    fs::create_dir(destination)?;
    for item in fs::read_dir(source)? {
        let item = item?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| io::Error::other(CHANGED))?;
        component(&name)?;
        let from = item.path();
        let to = destination.join(name);
        let metadata = from.symlink_metadata()?;
        if metadata.is_symlink() {
            return Err(io::Error::other(CHANGED));
        }
        if metadata.is_dir() {
            copy_tree(&from, &to)?;
        } else if metadata.is_file() {
            let identity = swap::identity(&from)?;
            copy_file(&from, &to, &identity)?;
        } else {
            return Err(io::Error::other(CHANGED));
        }
    }
    sync(destination)
}

fn copy_log_tail(game: &Path, target: &Path) -> io::Result<()> {
    const LIMIT: u64 = 65_537;
    let source = game.join("launcher.log");
    match source.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
        Ok(_) => {}
    }
    let metadata = regular(&source)?;
    let mut input = File::open(&source)?;
    input.seek(SeekFrom::Start(metadata.len().saturating_sub(LIMIT)))?;
    let destination = target.join("launcher.log");
    let mut temp = NamedTempFile::new_in(target)?;
    io::copy(&mut input.take(LIMIT), temp.as_file_mut())?;
    temp.as_file().sync_all()?;
    temp.persist(destination).map_err(|error| error.error)?;
    Ok(())
}

fn build_staged(game: &Path, target: &Path, baseline: &Snapshot) -> io::Result<()> {
    fs::create_dir(target)?;
    let mods = target.join("mods");
    fs::create_dir(&mods)?;
    for entry in &baseline.files {
        copy_file(
            &game.join("mods").join(&entry.name),
            &mods.join(&entry.name),
            &entry.identity,
        )?;
    }
    swap::clone_undo(game, target).map_err(io::Error::other)?;
    copy_log_tail(game, target)?;
    sync(&mods)?;
    sync(target)
}

fn optional_identity(path: &Path) -> io::Result<Option<swap::Identity>> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
        Ok(_) => swap::identity(path).map(Some),
    }
}

fn initialize(game: &Path) -> io::Result<Record> {
    let binding = swap::instance_binding(game)?;
    let baseline = snapshot(game, true)?;
    let undo = optional_identity(&game.join(".dimensions-undo.json"))?;
    let temp = tempfile::Builder::new()
        .prefix(".dimensions-mod-queue-init-")
        .tempdir_in(game)?;
    let plan = temp.path().join(PLAN);
    fs::create_dir(&plan)?;
    build_staged(game, &plan.join(GAME), &baseline)?;
    if swap::instance_binding(game)? != binding
        || snapshot(game, true)? != baseline
        || optional_identity(&game.join(".dimensions-undo.json"))? != undo
    {
        return Err(io::Error::other(CHANGED));
    }
    let record = Record {
        version: VERSION,
        game: binding,
        baseline,
        undo,
    };
    write_json(&plan.join(RECORD), &record)?;
    let kept = temp.keep();
    match fs::rename(&kept, queue(game)) {
        Ok(()) => {
            sync(game)?;
            Ok(record)
        }
        Err(error) => {
            let _ = remove_tree(&kept);
            Err(error)
        }
    }
}

fn load(game: &Path) -> io::Result<Record> {
    directory(&queue(game))?;
    directory(&plan(game))?;
    directory(&staged(game))?;
    let record: Record = read_json(&plan(game).join(RECORD))?;
    if record.version != VERSION || record.game != swap::instance_binding(game)? {
        return Err(io::Error::other(CHANGED));
    }
    Ok(record)
}

fn queue_exists(game: &Path) -> io::Result<bool> {
    match queue(game).symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error),
        Ok(metadata) if metadata.is_dir() && !metadata.is_symlink() => Ok(true),
        Ok(_) => Err(io::Error::other(CHANGED)),
    }
}

fn refresh_log(game: &Path, effective: &Path) -> io::Result<()> {
    copy_log_tail(game, effective)
}

/// Cheap pending-state query. It does not hash the Mod set.
pub fn has_pending(game: &Path) -> Result<bool, String> {
    queue_exists(game).map_err(message)
}

/// Runs a read against the staged desired game when present, otherwise live.
pub fn read<T>(game: &Path, read: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    if !queue_exists(game).map_err(message)? {
        return read(game);
    }
    let _guard = lock(game).map_err(message)?;
    let _record = load(game).map_err(message)?;
    swap::ensure_settled(&staged(game))?;
    refresh_log(game, &staged(game)).map_err(message)?;
    read(&staged(game))
}

/// Serializes a mutation onto an independent desired game tree. `check` runs
/// under the queue lock before the queue is created or changed.
pub fn edit_checked<T>(
    game: &Path,
    check: impl FnOnce() -> Result<(), String>,
    operation: impl FnOnce(&Path) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = lock(game).map_err(message)?;
    check()?;
    let newly_created = !queue_exists(game).map_err(message)?;
    if newly_created {
        initialize(game).map_err(message)?;
    }
    let record = load(game).map_err(message)?;
    swap::recover_locked(&staged(game))?;
    refresh_log(game, &staged(game)).map_err(message)?;
    let result = operation(&staged(game));
    match result {
        Err(error) if newly_created => {
            retire_queue(game, DISCARDED).map_err(message)?;
            Err(error)
        }
        Err(error) => Err(error),
        Ok(value) => {
            swap::ensure_settled(&staged(game))?;
            let desired = snapshot(&staged(game), false).map_err(message)?;
            if same_contents(&record.baseline, &desired) {
                retire_queue(game, DISCARDED).map_err(message)?;
            }
            Ok(value)
        }
    }
}

#[cfg(test)]
fn edit<T>(game: &Path, operation: impl FnOnce(&Path) -> Result<T, String>) -> Result<T, String> {
    edit_checked(game, || Ok(()), operation)
}

/// Reads the future Mod environment under the queue lock. A live-only read
/// creates no queue or lock file.
pub fn effective<T>(
    game: &Path,
    read: impl FnOnce(&Path) -> Result<T, String>,
) -> Result<T, String> {
    if !queue_exists(game).map_err(message)? {
        return read(game);
    }
    let _guard = lock(game).map_err(message)?;
    let shown = preview_locked(game).map_err(message)?;
    if shown.as_ref().is_some_and(|preview| preview.conflicted) {
        return Err(CHANGED.into());
    }
    read(&staged(game))
}

fn preview_locked(game: &Path) -> io::Result<Option<Preview>> {
    if !queue_exists(game)? {
        return Ok(None);
    }
    let record = load(game)?;
    let current = snapshot(game, true)?;
    let desired = snapshot(&staged(game), false)?;
    let change_list = changes(&record.baseline, &desired, false);
    let mut conflicts = changes(&record.baseline, &current, true);
    let current_undo = optional_identity(&game.join(".dimensions-undo.json"))?;
    let desired_undo = optional_identity(&staged(game).join(".dimensions-undo.json"))?;
    if current_undo != record.undo {
        conflicts.push(Change {
            name: ".dimensions-undo.json".into(),
            kind: ChangeKind::Modified,
        });
    }
    let fingerprint = fingerprint(&record, &current, &desired, &current_undo, &desired_undo)?;
    Ok(Some(Preview {
        changes: change_list,
        conflicted: !conflicts.is_empty(),
        conflicts,
        fingerprint,
    }))
}

fn fingerprint(
    record: &Record,
    current: &Snapshot,
    desired: &Snapshot,
    current_undo: &Option<swap::Identity>,
    desired_undo: &Option<swap::Identity>,
) -> io::Result<String> {
    let bytes = serde_json::to_vec(&(
        record.version,
        &record.game,
        &record.baseline,
        &record.undo,
        current,
        desired,
        current_undo,
        desired_undo,
    ))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

/// Performs the full hashes needed by the explicit preview screen.
pub fn preview(game: &Path) -> Result<Option<Preview>, String> {
    let _guard = lock(game).map_err(message)?;
    preview_locked(game).map_err(message)
}

fn merge_external(
    game: &Path,
    record: &mut Record,
    current: &Snapshot,
    desired: &Snapshot,
) -> io::Result<()> {
    let baseline = by_name(&record.baseline);
    let current_map = by_name(current);
    let desired_map = by_name(desired);
    let names = baseline
        .keys()
        .chain(current_map.keys())
        .chain(desired_map.keys())
        .copied()
        .collect::<BTreeSet<_>>();
    for name in &names {
        let before = baseline.get(name).copied();
        let live = current_map.get(name).copied();
        let pending = desired_map.get(name).copied();
        let outside_changed = !semantic(before, live);
        let pending_changed = !semantic(before, pending);
        if outside_changed && pending_changed && !semantic(live, pending) {
            return Err(io::Error::other(
                "The same Mod changed both outside and inside the pending set",
            ));
        }
    }
    for name in names {
        let before = baseline.get(name).copied();
        let live = current_map.get(name).copied();
        let pending = desired_map.get(name).copied();
        if !semantic(before, live) && semantic(before, pending) {
            let destination = staged(game).join("mods").join(name);
            if let Some(live) = live {
                copy_file(&game.join("mods").join(name), &destination, &live.identity)?;
            } else {
                match destination.symlink_metadata() {
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(error) => return Err(error),
                    Ok(_) => fs::remove_file(destination)?,
                }
            }
        }
    }
    if snapshot(game, true)? != *current {
        return Err(io::Error::other(CHANGED));
    }
    record.baseline = current.clone();
    write_json(&plan(game).join(RECORD), record)
}

fn retire_target(game: &Path, name: &str) -> io::Result<PathBuf> {
    let token = name
        .strip_prefix(&format!("{APPLIED}-"))
        .or_else(|| name.strip_prefix(&format!("{DISCARDED}-")))
        .ok_or_else(|| io::Error::other(CHANGED))?;
    uuid::Uuid::parse_str(token).map_err(|_| io::Error::other(CHANGED))?;
    Ok(game.join(name))
}

fn finish_retire(game: &Path) -> io::Result<()> {
    let marker_path = game.join(RETIRE);
    let mut marker: Retire = read_json(&marker_path)?;
    if marker.version != VERSION || marker.game != swap::instance_binding(game)? {
        return Err(io::Error::other(CHANGED));
    }
    let target = retire_target(game, &marker.target)?;
    let source = queue(game);
    if !marker.cleanup {
        let receipt_path = if source.try_exists()? {
            source.join(RETIRE_RECEIPT)
        } else {
            target.join(RETIRE_RECEIPT)
        };
        let receipt: Retire = read_json(&receipt_path)?;
        if receipt != marker {
            return Err(io::Error::other(CHANGED));
        }
        if source.try_exists()? {
            if target.try_exists()? {
                return Err(io::Error::other(CHANGED));
            }
            fs::rename(&source, &target)?;
            sync(game)?;
        }
        marker.cleanup = true;
        write_json(&marker_path, &marker)?;
    }
    remove_tree(&target)?;
    let saved: Retire = read_json(&marker_path)?;
    if saved != marker {
        return Err(io::Error::other(CHANGED));
    }
    fs::remove_file(marker_path)?;
    sync(game)
}

fn retire_queue(game: &Path, target: &str) -> io::Result<()> {
    let marker_path = game.join(RETIRE);
    if marker_path.try_exists()? {
        return finish_retire(game);
    }
    if !matches!(target, APPLIED | DISCARDED) {
        return Err(io::Error::other(CHANGED));
    }
    let token = uuid::Uuid::now_v7().to_string();
    let target = format!("{target}-{token}");
    let destination = retire_target(game, &target)?;
    if destination.try_exists()? {
        return Err(io::Error::other(CHANGED));
    }
    let marker = Retire {
        version: VERSION,
        game: swap::instance_binding(game)?,
        token,
        target,
        cleanup: false,
    };
    write_json(&queue(game).join(RETIRE_RECEIPT), &marker)?;
    write_json(&marker_path, &marker)?;
    finish_retire(game)
}

/// Confirms a conflict decision against the exact preview fingerprint.
pub fn resolve(
    game: &Path,
    expected: &str,
    resolution: Resolution,
    check: impl FnOnce() -> Result<(), String>,
) -> Result<Option<Preview>, String> {
    let _guard = lock(game).map_err(message)?;
    check()?;
    let shown = preview_locked(game).map_err(message)?;
    let Some(shown) = shown else {
        return Ok(None);
    };
    if shown.fingerprint != expected {
        return Err(CHANGED.into());
    }
    match resolution {
        Resolution::Discard => {
            retire_queue(game, DISCARDED).map_err(message)?;
            Ok(None)
        }
        Resolution::KeepPending => {
            let mut record = load(game).map_err(message)?;
            if optional_identity(&game.join(".dimensions-undo.json")).map_err(message)?
                != record.undo
            {
                return Err(CHANGED.into());
            }
            let current = snapshot(game, true).map_err(message)?;
            let desired = snapshot(&staged(game), false).map_err(message)?;
            merge_external(game, &mut record, &current, &desired).map_err(message)?;
            preview_locked(game).map_err(message)
        }
    }
}

fn prepare_publish(game: &Path, record: &Record) -> io::Result<Apply> {
    let source = staged(game).join("mods");
    let publish = plan(game).join(PUBLISH);
    if plan(game).join(APPLY).try_exists()? {
        return Err(io::Error::other("Mod apply recovery is already required"));
    }
    let desired_source = snapshot(&staged(game), false)?;
    let desired = if publish.try_exists()? {
        // A crash may leave a complete directory before the apply record. It is
        // never trusted by name: re-hash it and the source snapshot in full.
        directory(&publish)?;
        let candidate = snapshot_dir(&publish, true)?;
        if !same_contents(&desired_source, &candidate)
            || snapshot(&staged(game), false)? != desired_source
        {
            return Err(io::Error::other(
                "An unverified Mod publish residue requires recovery",
            ));
        }
        candidate
    } else {
        let temporary = tempfile::Builder::new()
            .prefix("publish-")
            .tempdir_in(plan(game))?;
        let candidate = temporary.path().join("mods");
        copy_tree(&source, &candidate)?;
        let copied = snapshot_dir(&candidate, true)?;
        if !same_contents(&desired_source, &copied)
            || snapshot(&staged(game), false)? != desired_source
        {
            return Err(io::Error::other(CHANGED));
        }
        fs::rename(&candidate, &publish)?;
        sync(&plan(game))?;
        copied
    };
    let apply = Apply {
        version: VERSION,
        game: record.game.clone(),
        baseline: record.baseline.clone(),
        desired,
        baseline_undo: record.undo.clone(),
        desired_undo: optional_identity(&staged(game).join(".dimensions-undo.json"))?,
    };
    write_json(&plan(game).join(APPLY), &apply)?;
    Ok(apply)
}

fn read_apply(game: &Path) -> io::Result<Option<Apply>> {
    let path = plan(game).join(APPLY);
    match path.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
        Ok(_) => {
            let apply: Apply = read_json(&path)?;
            if apply.version != VERSION || apply.game != swap::instance_binding(game)? {
                return Err(io::Error::other(CHANGED));
            }
            Ok(Some(apply))
        }
    }
}

fn absent(path: &Path) -> io::Result<bool> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
        Ok(_) => Ok(false),
    }
}

fn transition_apply(game: &Path, apply: &Apply) -> io::Result<()> {
    let current_undo = optional_identity(&game.join(".dimensions-undo.json"))?;
    let desired_undo_live = matches!(
        (&current_undo, &apply.desired_undo),
        (None, None) | (Some(_), Some(_))
    ) && match (&current_undo, &apply.desired_undo) {
        (None, None) => true,
        (Some(current), Some(desired)) => current.same_content(desired),
        _ => false,
    };
    if current_undo != apply.baseline_undo && !desired_undo_live {
        return Err(io::Error::other(CHANGED));
    }
    let live = game.join("mods");
    let old = plan(game).join(OLD);
    let publish = plan(game).join(PUBLISH);
    let live_state = snapshot(game, false)?;
    if apply.baseline.present
        && live_state == apply.baseline
        && absent(&old)?
        && snapshot_dir(&publish, true)? == apply.desired
    {
        fs::rename(&live, &old)?;
        sync(game)?;
    }
    let live_state = snapshot(game, false)?;
    let old_ok = if apply.baseline.present {
        directory(&old).is_ok() && snapshot_dir(&old, false)? == apply.baseline
    } else {
        absent(&old)?
    };
    if !live_state.present && old_ok {
        if snapshot_dir(&publish, true)? != apply.desired {
            return Err(io::Error::other(CHANGED));
        }
        fs::rename(&publish, &live)?;
        sync(game)?;
    }
    if snapshot(game, false)? != apply.desired || !old_ok || !absent(&publish)? {
        return Err(io::Error::other(CHANGED));
    }
    swap::publish_cloned_undo(
        &staged(game),
        game,
        apply.baseline_undo.as_ref(),
        apply.desired_undo.as_ref(),
    )
    .map_err(io::Error::other)?;
    retire_queue(game, APPLIED)
}

/// Applies after the caller has acquired the exclusive instance lock and W1
/// has settled the ended session.
pub fn apply_locked(game: &Path, expected: &str) -> Result<(), String> {
    let _guard = lock(game).map_err(message)?;
    let shown = preview_locked(game)
        .map_err(message)?
        .ok_or("No pending Mod changes")?;
    if shown.fingerprint != expected || shown.conflicted {
        return Err(CHANGED.into());
    }
    let record = load(game).map_err(message)?;
    let apply = prepare_publish(game, &record).map_err(message)?;
    transition_apply(game, &apply).map_err(message)
}

fn remove_tree(path: &Path) -> io::Result<()> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
        Ok(metadata) if metadata.is_symlink() || !metadata.is_dir() => {
            return Err(io::Error::other(CHANGED));
        }
        Ok(_) => {}
    }
    for item in fs::read_dir(path)? {
        let item = item?;
        let metadata = item.path().symlink_metadata()?;
        if metadata.is_symlink() {
            return Err(io::Error::other(CHANGED));
        }
        if metadata.is_dir() {
            remove_tree(&item.path())?;
        } else if metadata.is_file() {
            fs::remove_file(item.path())?;
        } else {
            return Err(io::Error::other(CHANGED));
        }
    }
    fs::remove_dir(path)
}

/// Finishes an interrupted apply. Caller holds the exclusive instance lock.
pub fn recover_locked(game: &Path) -> Result<(), String> {
    let marker = game.join(RETIRE);
    let retirement = match marker.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => return Err(error.to_string()),
        Ok(metadata) if metadata.is_file() && !metadata.is_symlink() => true,
        Ok(_) => return Err(CHANGED.into()),
    };
    let applying = queue_exists(game).map_err(message)?
        && plan(game).join(APPLY).try_exists().map_err(message)?;
    if !retirement && !applying {
        return Ok(());
    }
    let _guard = lock(game).map_err(message)?;
    if retirement {
        finish_retire(game).map_err(message)?;
    }
    if queue_exists(game).map_err(message)?
        && let Some(apply) = read_apply(game).map_err(message)?
    {
        transition_apply(game, &apply).map_err(message)?;
    }
    Ok(())
}

/// Blocks relocation/removal/migration while a queue or interrupted transition exists.
pub fn ensure_settled(game: &Path) -> Result<(), String> {
    for name in [QUEUE, RETIRE] {
        match game.join(name).symlink_metadata() {
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
            Ok(_) => return Err("Pending Mod changes must be resolved first".into()),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
