//! Permanent deletion of archived, ordinary instances. Pass the data root, not
//! `instances/`. These operations take the storage lock themselves; do not wrap
//! them in another storage guard. Run the scans and copies off the UI thread.
use crate::{library, migration, preferences, world_index, worlds};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

mod pending;
mod quarantine;
mod scan;
pub use quarantine::{merge_archive, removed, restore};

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct World {
    pub id: String,
    pub folder: String,
    pub name: String,
    pub independent: bool,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    pub instance_id: String,
    pub name: String,
    pub target: Option<String>,
    pub worlds: Vec<World>,
    pub fingerprint: String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Migrated {
    pub source_id: String,
    pub id: String,
    pub folder: String,
    pub sha256: String,
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    pub removal_id: String,
    pub preview: Preview,
    pub copies: Vec<Migrated>,
}

const CHANGED: &str = "The instance or its worlds changed. Review removal again.";

fn message(error: io::Error) -> String {
    error.to_string()
}

fn optional(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match preferences::checked_metadata(path) {
        Ok(_) => worlds::metadata(path).map(Some),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn storage(root: &Path, exclusive: bool) -> Result<Option<File>, String> {
    let path = root.join("storage.lock");
    let file = match optional(&path).map_err(message)? {
        Some(meta) if meta.is_file() => worlds::open_file(&path, exclusive),
        Some(_) => return Err("Invalid game storage lock".into()),
        None if !exclusive => return Ok(None),
        None => File::create_new(&path),
    }
    .map_err(message)?;
    if exclusive {
        file.try_lock()
    } else {
        file.try_lock_shared()
    }
    .map_err(|_| "Finish active game storage tasks before removing or restoring an instance")?;
    #[cfg(windows)]
    if exclusive {
        crate::runtime::check_storage(root)?;
    }
    Ok(Some(file))
}

fn games(root: &Path) -> Result<PathBuf, String> {
    if optional(&root.join(".games-relocation.json"))
        .map_err(message)?
        .is_some()
    {
        return Err("Finish moving game files first".into());
    }
    let configured = preferences::load(root)?.games;
    Ok(if configured.is_empty() {
        root.join("games")
    } else {
        configured.into()
    })
}

// runtime::instance_lock requires an active instance and creates missing game
// directories. Neither is appropriate for an archived or never-launched source.
fn idle(root: &Path, game: &Path, id: &str) -> Result<Option<File>, String> {
    if id.len() != 36 || uuid::Uuid::try_parse(id).is_err() {
        return Err("Invalid instance ID".into());
    }
    let marker = root.join("sessions").join(format!("{id}.json"));
    if optional(&marker).map_err(message)?.is_some() {
        return Err("Wait for the game session to finish".into());
    }
    crate::runtime::projection::ensure_settled(game)?;
    crate::mod_queue::ensure_settled(game)?;
    crate::mods::ensure_settled(game)?;
    let path = game.join("runtime.lock");
    let Some(meta) = optional(&path).map_err(message)? else {
        return Ok(None);
    };
    if !meta.is_file() {
        return Err("Invalid game lock".into());
    }
    let guard = worlds::open_file(&path, false).map_err(message)?;
    guard
        .try_lock()
        .map_err(|_| "A game or installation is already active")?;
    crate::runtime::projection::ensure_settled(game)?;
    crate::mod_queue::ensure_settled(game)?;
    crate::mods::ensure_settled(game)?;
    Ok(Some(guard))
}

fn instance(root: &Path, id: &str, archived: bool) -> Result<library::Instance, String> {
    let row = library::removal_instance(&root.join("instances"), id)?;
    library::branch::ensure_ready(root, &row)?;
    if row.archived != archived || migration::legacy_player(root, &row)? {
        return Err(if archived {
            "Select an archived, regular instance"
        } else {
            "Select an active, regular destination"
        }
        .into());
    }
    Ok(row)
}

struct Review {
    preview: Preview,
    target: Option<library::Instance>,
    record_hash: [u8; 32],
    cover: Option<[u8; 32]>,
    inventory: [u8; 32],
    // Keep native locks until the review is consumed. worlds::copy must acquire
    // its own locks; do not double-open a POSIX session.lock in this process.
    sessions: Vec<File>,
}

fn review(root: &Path, games: &Path, id: &str, target: Option<&str>) -> Result<Review, String> {
    let mut source = instance(root, id, true)?;
    let mut hash = Sha256::new();
    scan::field(&mut hash, games.as_os_str().as_encoded_bytes());
    let record_hash = scan::record(&root.join("instances"), id).map_err(message)?;
    hash.update(record_hash);
    let cover = scan::cover(&root.join("covers").join(id)).map_err(message)?;
    if let Some(stamp) = cover {
        hash.update(stamp);
    }
    let target = target.map(|dest| instance(root, dest, false)).transpose()?;
    if let Some(dest) = &target {
        hash.update(scan::record(&root.join("instances"), &dest.id).map_err(message)?);
        if optional(&games.join(&dest.id))
            .map_err(message)?
            .is_some_and(|meta| !meta.is_dir())
        {
            return Err("Invalid destination game directory".into());
        }
    }
    // Discovery hides archived rows. Only this in-memory view participates;
    // never unarchive on disk or guess ownership from the loader here.
    source.archived = false;
    let mut worlds: Vec<_> = world_index::list(root, std::slice::from_ref(&source))?
        .into_iter()
        .map(|entry| World {
            id: entry.id,
            folder: entry.folder,
            name: entry.name,
            independent: entry.independent,
        })
        .collect();
    worlds.sort_unstable_by(|a, b| a.folder.cmp(&b.folder));
    serde_json::to_writer(&mut hash, &worlds).map_err(|e| e.to_string())?;
    let mut sessions = Vec::new();
    let inventory =
        scan::inspect(&games.join(id), &worlds, Some(&mut sessions)).map_err(message)?;
    hash.update(inventory);
    Ok(Review {
        record_hash,
        cover,
        inventory,
        preview: Preview {
            instance_id: source.id,
            name: source.name,
            target: target.as_ref().map(|row| row.id.clone()),
            worlds,
            fingerprint: format!("{:x}", hash.finalize()),
        },
        target,
        sessions,
    })
}

/// `None` lists the worlds before a destination is chosen. For independent
/// worlds request a fresh preview with the chosen destination before confirming.
pub fn preview(root: &Path, id: &str, target: Option<&str>) -> Result<Preview, String> {
    let _storage = storage(root, false)?;
    let games = games(root)?;
    let _source = idle(root, &games.join(id), id)?;
    let _target = target
        .map(|dest| idle(root, &games.join(dest), dest))
        .transpose()?;
    Ok(review(root, &games, id, target)?.preview)
}

struct Verified {
    copy: Migrated,
    snapshot: [u8; 32],
}

fn migrate(
    root: &Path,
    games: &Path,
    preview: &Preview,
    dest: &library::Instance,
    guard: &mut Option<File>,
) -> Result<Vec<Verified>, String> {
    let game = games.join(&preview.instance_id);
    let to = games.join(&dest.id);
    if optional(&to).map_err(message)?.is_none() {
        fs::create_dir(&to).map_err(message)?;
    }
    let saves = to.join("saves");
    match optional(&saves).map_err(message)? {
        None => fs::create_dir(&saves).map_err(message)?,
        Some(meta) if meta.is_dir() => (),
        Some(_) => return Err("Invalid destination saves directory".into()),
    }
    let mut pending = Vec::new();
    for world in preview.worlds.iter().filter(|w| w.independent) {
        pending.push(pending::publish(&game, &to, world)?);
    }
    // The copy is becoming the only surviving world. Persist its published
    // path as well as the files and subdirectories verified during staging.
    crate::swap::sync_dir(&saves).map_err(message)?;
    crate::swap::sync_dir(&to).map_err(message)?;
    let entries = world_index::list(root, std::slice::from_ref(dest))?;
    let mut verified = Vec::with_capacity(pending.len());
    // configure takes its own target game lock under the index lock. We still
    // hold exclusive storage, so no bridge operation can launch or relocate it.
    drop(guard.take());
    for pending::Copy {
        source_id,
        folder,
        sha256,
        snapshot,
    } in pending
    {
        let entry = entries.iter().find(|e| e.folder == folder).ok_or(CHANGED)?;
        if preview.worlds.iter().any(|w| w.id == entry.id) {
            return Err("Destination aliases the original world".into());
        }
        pending::configure(root, &to, &dest.id, &source_id, &entry.id)?;
        verified.push(Verified {
            copy: Migrated {
                source_id,
                id: entry.id.clone(),
                folder,
                sha256,
            },
            snapshot,
        });
    }
    crate::swap::sync_dir(root).map_err(message)?;
    *guard = idle(root, &to, &dest.id)?;
    Ok(verified)
}

/// Permanently delete the reviewed record and game, including its backups.
/// Confirm exactly the private world IDs shown in the preview. Independent
/// worlds must have verified, separately owned copies at the chosen destination.
pub fn delete(
    root: &Path,
    id: &str,
    target: Option<&str>,
    fingerprint: &str,
    confirmed_private: &[String],
) -> Result<(), String> {
    remove(
        root,
        id,
        target,
        fingerprint,
        confirmed_private,
        quarantine::Disposition::Delete,
    )
    .map(drop)
}

// Produce a pre-deletion-format removal for migration and recovery tests.
#[cfg(test)]
pub(crate) fn confirm(
    root: &Path,
    id: &str,
    target: Option<&str>,
    fingerprint: &str,
    confirmed_private: &[String],
) -> Result<Receipt, String> {
    remove(
        root,
        id,
        target,
        fingerprint,
        confirmed_private,
        quarantine::Disposition::Legacy,
    )
}

fn remove(
    root: &Path,
    id: &str,
    target: Option<&str>,
    fingerprint: &str,
    confirmed_private: &[String],
    disposition: quarantine::Disposition,
) -> Result<Receipt, String> {
    let _storage = storage(root, true)?;
    let games = games(root)?;
    let _source = idle(root, &games.join(id), id)?;
    let mut guard = target
        .map(|dest| idle(root, &games.join(dest), dest))
        .transpose()?
        .flatten();
    let Review {
        preview,
        target: destination,
        sessions,
        ..
    } = review(root, &games, id, target)?;
    if preview.fingerprint != fingerprint {
        return Err(CHANGED.into());
    }
    let mut private: HashSet<_> = preview
        .worlds
        .iter()
        .filter(|w| !w.independent)
        .map(|w| w.id.as_str())
        .collect();
    if confirmed_private.len() != private.len()
        || !confirmed_private
            .iter()
            .all(|id| private.remove(id.as_str()))
    {
        return Err("Explicitly confirm each private world in this preview".into());
    }
    drop(sessions);
    let verified = if preview.worlds.iter().any(|w| w.independent) {
        let dest = destination
            .as_ref()
            .ok_or("Choose a destination for independent worlds")?;
        migrate(root, &games, &preview, dest, &mut guard)?
    } else {
        Vec::new()
    };
    let _library = library::lock(&root.join("instances")).map_err(message)?;
    let current = review(root, &games, id, target)?;
    if current.preview != preview || self::games(root)? != games {
        return Err(CHANGED.into());
    }
    let mut copies = Vec::with_capacity(verified.len());
    if let Some(dest) = &current.target
        && !verified.is_empty()
    {
        let entries = world_index::list(root, std::slice::from_ref(dest))?;
        let saves = games.join(&dest.id).join("saves");
        // Persist both the published names and the ownership index before
        // retiring the only other copy, even on separate storage volumes.
        crate::swap::sync_dir(&saves).map_err(message)?;
        crate::swap::sync_dir(root).map_err(message)?;
        for Verified { copy, snapshot } in verified {
            if !entries.iter().any(|e| {
                e.id == copy.id
                    && e.folder == copy.folder
                    && e.independent
                    && e.default_instance.as_ref() == Some(&dest.id)
            }) || !scan::unchanged(&saves.join(&copy.folder), snapshot).map_err(message)?
            {
                return Err("Cannot verify the new world's ownership or contents".into());
            }
            copies.push(copy);
        }
    }
    crate::operation::commit()?;
    let receipt = quarantine::store(root, &games, current, copies, disposition)?;
    if let Some(dest) = target {
        let to = games.join(dest);
        for copy in &receipt.copies {
            pending::finish(&to, &copy.source_id);
        }
    }
    Ok(receipt)
}

#[cfg(test)]
mod tests;
