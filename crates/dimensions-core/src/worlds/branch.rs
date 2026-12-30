use super::{StagedWorld, Stamp, content, directory, metadata, session, session_stamp, walk};
use crate::{operation, runtime::world_lease, world_index::scan::world_id};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, ErrorKind},
    path::{Component, Path, PathBuf},
};

const MAX_ENTRIES: usize = 1_000_000;
const MAX_COPY_BYTES: u64 = 8 * 1024 * 1024 * 1024 * 1024;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Choice {
    /// Physical identity of the source world directory.
    pub id: String,
    pub folder: String,
    pub name: String,
    /// Logical bytes copied, excluding the native session lock.
    pub bytes: u64,
    /// Physical identity of the source `saves` directory.
    pub source_id: String,
    /// Physical identity of the source `level.dat` file.
    pub level_id: String,
    /// Digest of every copied path and byte, including `level.dat`.
    pub digest: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(crate) struct Receipt {
    pub source_id: String,
    pub source_level_id: String,
    pub child_id: String,
    pub child_level_id: String,
    pub folder: String,
    pub name: String,
    pub bytes: u64,
    pub digest: String,
}

struct Captured {
    choice: Choice,
    path: PathBuf,
    _lease: File,
    session: Option<(File, Stamp)>,
}

/// A pinned set of explicitly selected source worlds. The held directory and
/// native session locks are deliberately not serializable or cloneable.
pub(crate) struct Selection {
    game: PathBuf,
    source_id: String,
    worlds: Vec<Captured>,
}

struct Inspection {
    bytes: u64,
    name: String,
    level_id: String,
    digest: String,
}

fn hash_field(digest: &mut Sha256, value: &[u8]) {
    digest.update((value.len() as u64).to_be_bytes());
    digest.update(value);
}

fn clean_relative(path: &Path) -> io::Result<String> {
    let mut value = String::new();
    for part in path.components() {
        let Component::Normal(part) = part else {
            return Err(io::Error::other("Invalid world entry"));
        };
        let part = part
            .to_str()
            .ok_or_else(|| io::Error::other("A world filename is not valid Unicode"))?;
        if !value.is_empty() {
            value.push('/');
        }
        value.push_str(part);
    }
    Ok(value)
}

fn entries(world: &Path) -> io::Result<BTreeMap<PathBuf, Stamp>> {
    let mut entries = BTreeMap::new();
    walk(world.to_owned(), 0, &mut |path, stamp| {
        operation::checkpoint().map_err(io::Error::other)?;
        let relative = path.strip_prefix(world).map_err(io::Error::other)?;
        if relative.as_os_str().is_empty() || relative == Path::new("session.lock") {
            return Ok(());
        }
        clean_relative(relative)?;
        if entries.len() == MAX_ENTRIES {
            return Err(io::Error::other("World contains too many entries"));
        }
        entries.insert(relative.to_owned(), stamp);
        Ok(())
    })?;
    Ok(entries)
}

fn inspect_world(world: &Path, folder: &str) -> io::Result<Inspection> {
    directory(world)?;
    let before_level = super::projection::level_identity(world)?;
    let before = entries(world)?;
    let level = before
        .get(Path::new("level.dat"))
        .filter(|stamp| !stamp.directory)
        .ok_or_else(|| io::Error::other("Missing world data"))?;
    if level.len > MAX_COPY_BYTES {
        return Err(io::Error::other("World is too large to copy safely"));
    }

    let mut bytes = 0_u64;
    let mut digest = Sha256::new();
    hash_field(&mut digest, b"dimensions-branch-world-v1");
    for (relative, stamp) in &before {
        operation::checkpoint().map_err(io::Error::other)?;
        let key = clean_relative(relative)?;
        hash_field(
            &mut digest,
            if stamp.directory {
                b"directory"
            } else {
                b"file"
            },
        );
        hash_field(&mut digest, key.as_bytes());
        if !stamp.directory {
            bytes = bytes
                .checked_add(stamp.len)
                .filter(|total| *total <= MAX_COPY_BYTES)
                .ok_or_else(|| io::Error::other("World is too large to copy safely"))?;
            hash_field(&mut digest, &stamp.len.to_be_bytes());
            let checksum = content(&world.join(relative), stamp, io::sink())?;
            hash_field(&mut digest, checksum.as_slice());
        }
    }
    let name = super::level_name(&world.join("level.dat")).unwrap_or_else(|| folder.to_owned());
    let after = entries(world)?;
    let after_level = super::projection::level_identity(world)?;
    if before != after || before_level != after_level {
        return Err(io::Error::other("World changed while reading"));
    }
    Ok(Inspection {
        bytes,
        name,
        level_id: before_level,
        digest: format!("{:x}", digest.finalize()),
    })
}

fn source_root(game: &Path) -> io::Result<(PathBuf, String)> {
    directory(game)?;
    let saves = game.join("saves");
    directory(&saves)?;
    let id = world_id(&saves)?;
    Ok((saves, id))
}

/// Lists physical save choices without creating storage or acquiring locks.
pub(crate) fn options(game: &Path) -> Result<Vec<Choice>, String> {
    let (saves, source_id) = match source_root(game) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error.to_string()),
        Ok(source) => source,
    };
    let mut folders = Vec::new();
    for entry in fs::read_dir(&saves).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let Ok(folder) = entry.file_name().into_string() else {
            continue;
        };
        if !super::valid_folder(&folder) {
            continue;
        }
        let path = entry.path();
        match metadata(&path) {
            Ok(meta) if meta.is_dir() => (),
            Ok(_) => continue,
            Err(error) => return Err(error.to_string()),
        }
        match metadata(&path.join("level.dat")) {
            Ok(meta) if meta.is_file() => folders.push((folder, path)),
            Ok(_) => continue,
            Err(error) if error.kind() == ErrorKind::NotFound => continue,
            Err(error) => return Err(error.to_string()),
        }
    }
    folders.sort_unstable_by(|left, right| left.0.cmp(&right.0));

    let mut choices = Vec::with_capacity(folders.len());
    for (folder, path) in folders {
        operation::checkpoint()?;
        let id = world_id(&path).map_err(|error| error.to_string())?;
        let inspected = inspect_world(&path, &folder).map_err(|error| error.to_string())?;
        choices.push(Choice {
            id,
            folder,
            name: inspected.name,
            bytes: inspected.bytes,
            source_id: source_id.clone(),
            level_id: inspected.level_id,
            digest: inspected.digest,
        });
    }
    choices.sort_unstable_by(|left, right| left.id.cmp(&right.id));
    if choices.windows(2).any(|pair| pair[0].id == pair[1].id) {
        return Err("Two save folders alias the same physical world".into());
    }
    if world_id(&saves).map_err(|error| error.to_string())? != source_id {
        return Err("World source changed while listing choices".into());
    }
    Ok(choices)
}

fn verify_content(choice: &Choice, inspected: &Inspection) -> Result<(), String> {
    if choice.bytes != inspected.bytes
        || choice.name != inspected.name
        || choice.digest != inspected.digest
    {
        return Err(format!("Selected world changed: {}", choice.folder));
    }
    Ok(())
}

fn verify_choice(choice: &Choice, inspected: &Inspection) -> Result<(), String> {
    verify_content(choice, inspected)?;
    if choice.level_id != inspected.level_id {
        return Err(format!("Selected world changed: {}", choice.folder));
    }
    Ok(())
}

fn verify_session(world: &Captured) -> io::Result<()> {
    if session_stamp(&world.path.join("session.lock"))?.as_ref()
        != world.session.as_ref().map(|(_, stamp)| stamp)
    {
        return Err(io::Error::other("World changed while selected"));
    }
    Ok(())
}

fn verify_captured(world: &Captured) -> Result<(), String> {
    if world_id(&world.path).map_err(|error| error.to_string())? != world.choice.id {
        return Err(format!(
            "Selected world was replaced: {}",
            world.choice.folder
        ));
    }
    verify_session(world).map_err(|error| error.to_string())?;
    let inspected =
        inspect_world(&world.path, &world.choice.folder).map_err(|error| error.to_string())?;
    verify_choice(&world.choice, &inspected)?;
    verify_session(world).map_err(|error| error.to_string())
}

/// Pins only the explicitly selected worlds, in stable physical identity order.
pub(crate) fn capture(
    game: &Path,
    choices: &[Choice],
    selected: &[String],
) -> Result<Selection, String> {
    if selected.is_empty() {
        return Ok(Selection {
            game: game.to_owned(),
            source_id: String::new(),
            worlds: Vec::new(),
        });
    }
    let mut unique = BTreeSet::new();
    if selected.iter().any(|id| !unique.insert(id.as_str())) {
        return Err("A world was selected more than once".into());
    }

    let (saves, source_id) = source_root(game).map_err(|error| error.to_string())?;
    let mut requested = Vec::with_capacity(selected.len());
    for id in selected {
        let mut matches = choices.iter().filter(|choice| choice.id == *id);
        let choice = matches
            .next()
            .ok_or_else(|| format!("Unknown selected world: {id}"))?;
        if matches.next().is_some() {
            return Err(format!("Ambiguous selected world: {id}"));
        }
        if choice.source_id != source_id {
            return Err(format!("Selected world came from another source: {id}"));
        }
        if !super::valid_folder(&choice.folder) {
            return Err("Invalid selected world folder".into());
        }
        let path = saves.join(&choice.folder);
        if world_id(&path).map_err(|error| error.to_string())? != choice.id {
            return Err(format!("Selected world was replaced: {}", choice.folder));
        }
        requested.push((choice.clone(), path));
    }
    requested.sort_unstable_by(|left, right| left.0.id.cmp(&right.0.id));

    let mut worlds = Vec::with_capacity(requested.len());
    for (choice, path) in requested {
        operation::checkpoint()?;
        let lease = world_lease::read(&path).map_err(|error| error.to_string())?;
        if world_id(&path).map_err(|error| error.to_string())? != choice.id {
            return Err(format!("Selected world was replaced: {}", choice.folder));
        }
        worlds.push(Captured {
            choice,
            path,
            _lease: lease,
            session: None,
        });
    }
    for world in &mut worlds {
        world.session =
            session(&world.path.join("session.lock")).map_err(|error| error.to_string())?;
    }
    let selection = Selection {
        game: game.to_owned(),
        source_id,
        worlds,
    };
    selection.verify()?;
    Ok(selection)
}

impl Selection {
    /// Revalidates the source root, physical worlds and exact selected content.
    pub(crate) fn verify(&self) -> Result<(), String> {
        if self.worlds.is_empty() {
            return Ok(());
        }
        let (_, source_id) = source_root(&self.game).map_err(|error| error.to_string())?;
        if source_id != self.source_id {
            return Err("World source was replaced".into());
        }
        for world in &self.worlds {
            operation::checkpoint()?;
            verify_captured(world)?;
        }
        Ok(())
    }

    /// Creates one independently verified copy for every selected source world.
    pub(crate) fn copy_to(&self, child_game: &Path) -> Result<Vec<Receipt>, String> {
        if self.worlds.is_empty() {
            return Ok(Vec::new());
        }
        self.verify()?;
        directory(child_game).map_err(|error| error.to_string())?;
        super::separate_roots(&self.game, child_game).map_err(|error| error.to_string())?;
        let saves = child_game.join("saves");
        match metadata(&saves) {
            Err(error) if error.kind() == ErrorKind::NotFound => (),
            Err(error) => return Err(error.to_string()),
            Ok(meta) if !meta.is_dir() => return Err("Child saves path is not a directory".into()),
            Ok(_)
                if fs::read_dir(&saves)
                    .map_err(|error| error.to_string())?
                    .next()
                    .is_some() =>
            {
                return Err("Child saves directory is not empty".into());
            }
            Ok(_) => (),
        }

        let mut receipts = Vec::with_capacity(self.worlds.len());
        for world in &self.worlds {
            operation::checkpoint()?;
            let staged = StagedWorld::new(&world.path, &saves, world.session.as_ref())
                .map_err(|error| error.to_string())?;
            let staged_path = staged.stage.path().join("world");
            let folder = staged
                .publish_checked(&world.choice.folder, &staged_path, || {
                    operation::checkpoint().map_err(io::Error::other)?;
                    verify_captured(world).map_err(io::Error::other)
                })
                .map_err(|error| error.to_string())?;
            if folder != world.choice.folder {
                return Err("A child world folder appeared during copying".into());
            }
            let copied = saves.join(&folder);
            let child_id = world_id(&copied).map_err(|error| error.to_string())?;
            if child_id == world.choice.id {
                return Err("A child world aliases its source".into());
            }
            let inspected = inspect_world(&copied, &folder).map_err(|error| error.to_string())?;
            verify_content(&world.choice, &inspected)?;
            receipts.push(Receipt {
                source_id: world.choice.id.clone(),
                source_level_id: world.choice.level_id.clone(),
                child_id,
                child_level_id: inspected.level_id,
                folder,
                name: inspected.name,
                bytes: inspected.bytes,
                digest: inspected.digest,
            });
        }
        verify_copies(child_game, &receipts)?;
        self.verify()?;
        Ok(receipts)
    }
}

/// Revalidates the complete child `saves` set and returns the exact paths that
/// are safe to pass to admission. Extra or replaced entries are rejected.
pub(crate) fn verify_copies(
    child_game: &Path,
    receipts: &[Receipt],
) -> Result<Vec<PathBuf>, String> {
    directory(child_game).map_err(|error| error.to_string())?;
    let mut folders = BTreeSet::new();
    let mut child_ids = BTreeSet::new();
    for receipt in receipts {
        if !super::valid_folder(&receipt.folder)
            || !folders.insert(receipt.folder.as_str())
            || !child_ids.insert(receipt.child_id.as_str())
            || receipt.source_id == receipt.child_id
        {
            return Err("Invalid or duplicate child world receipt".into());
        }
    }

    let saves = child_game.join("saves");
    match metadata(&saves) {
        Err(error) if error.kind() == ErrorKind::NotFound && receipts.is_empty() => {
            return Ok(Vec::new());
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err("Child saves directory is missing".into());
        }
        Err(error) => return Err(error.to_string()),
        Ok(meta) if !meta.is_dir() => return Err("Child saves path is not a directory".into()),
        Ok(_) => (),
    }

    let mut seen = BTreeSet::new();
    for entry in fs::read_dir(&saves).map_err(|error| error.to_string())? {
        let entry = entry.map_err(|error| error.to_string())?;
        let folder = entry
            .file_name()
            .into_string()
            .map_err(|_| "A child world folder is not valid Unicode".to_owned())?;
        if !folders.contains(folder.as_str()) || !seen.insert(folder.clone()) {
            return Err(format!("Unexpected child world: {folder}"));
        }
        if !metadata(&entry.path())
            .map_err(|error| error.to_string())?
            .is_dir()
        {
            return Err(format!("Child world is not a directory: {folder}"));
        }
    }
    if seen.len() != receipts.len() {
        return Err("A copied child world is missing".into());
    }

    let mut paths = Vec::with_capacity(receipts.len());
    for receipt in receipts {
        operation::checkpoint()?;
        let path = saves.join(&receipt.folder);
        if world_id(&path).map_err(|error| error.to_string())? != receipt.child_id {
            return Err(format!(
                "Copied child world was replaced: {}",
                receipt.folder
            ));
        }
        let inspected = inspect_world(&path, &receipt.folder).map_err(|error| error.to_string())?;
        if inspected.level_id != receipt.child_level_id
            || inspected.name != receipt.name
            || inspected.bytes != receipt.bytes
            || inspected.digest != receipt.digest
        {
            return Err(format!("Copied child world changed: {}", receipt.folder));
        }
        paths.push(path);
    }
    Ok(paths)
}

#[cfg(test)]
mod tests;
