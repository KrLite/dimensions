use super::{CHANGED, Migrated, Receipt, Review, games, idle, message, optional, scan, storage};
use crate::{library, migration, swap::sync_dir, worlds};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufReader},
    path::{Path, PathBuf},
};
use uuid::Uuid;

// Each side stays on its original volume, including when games are on another
// drive. Persist the receipt before hiding the record, then move the game last.
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Stored {
    receipt: Receipt,
    record_hash: [u8; 32],
    game: Option<(u64, u64)>,
}

pub(super) fn directory_id(path: &Path) -> io::Result<Option<(u64, u64)>> {
    let Some(meta) = optional(path)? else {
        return Ok(None);
    };
    if !meta.is_dir() {
        return Err(io::Error::other("Invalid game directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(Some((meta.dev(), meta.ino())))
    }
    #[cfg(windows)]
    {
        use std::{
            fs::File,
            os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
        };
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle,
        };
        let file = File::options()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: The handle and buffer are valid throughout the call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("Unexpected game link"));
        }
        Ok(Some((
            u64::from(info.dwVolumeSerialNumber),
            (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        )))
    }
    #[cfg(not(any(unix, windows)))]
    Err(io::Error::other("Cannot identify game storage"))
}

// Even a racing empty directory must not be replaced by removal or rollback.
pub(super) fn move_new(from: &Path, to: &Path) -> io::Result<()> {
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
        use windows_sys::Win32::Storage::FileSystem::MoveFileExW;
        let wide = |path: &Path| {
            path.as_os_str()
                .encode_wide()
                .chain([0])
                .collect::<Vec<_>>()
        };
        let from = wide(from);
        let to = wide(to);
        // SAFETY: The paths are NUL-terminated. No replace or cross-volume flags.
        if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } != 0 {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
    Err(io::Error::other("Exclusive folder moves are not supported"))
}

fn move_pair(first: (&Path, &Path), second: (&Path, &Path)) -> io::Result<()> {
    move_new(first.0, first.1)?;
    if let Err(error) = move_new(second.0, second.1) {
        if let Err(rollback) = move_new(first.1, first.0) {
            return Err(io::Error::other(format!(
                "{error}; rollback failed: {rollback}. Recover from {}",
                first.1.display()
            )));
        }
        return Err(error);
    }
    Ok(())
}

fn bin(root: &Path) -> PathBuf {
    root.join("instances/.removed")
}

fn hidden_game(games: &Path, removal_id: &str) -> PathBuf {
    games.join(format!(".removed-{removal_id}"))
}

pub(super) enum Disposition {
    Delete,
    #[cfg(test)]
    Legacy,
}

// Both legacy readers require a UUID directory. Retire the whole transaction
// with one no-replace rename, never by changing the receipt in place.
pub(super) fn commit(dir: &Path, removal_id: &str) -> io::Result<PathBuf> {
    let retired = dir.with_file_name(format!(".deleting-{removal_id}"));
    move_new(dir, &retired)?;
    Ok(retired)
}

// Only the freshly verified transaction may authorize erasure. A receipt
// discovered on disk, even a retired one, is never a cleanup instruction.
fn erase(
    retired: &Path,
    hidden: &Path,
    stored: &Stored,
    cover_path: &Path,
    cover: Option<[u8; 32]>,
) -> io::Result<()> {
    // The retirement must be durable before the first unlink on either volume.
    sync_dir(retired.parent().unwrap())?;
    let id = &stored.receipt.preview.instance_id;
    let receipt = retired.join("receipt.json");
    if !optional(&receipt)?.is_some_and(|meta| meta.is_file())
        || scan::record(retired, id)? != stored.record_hash
    {
        return Err(io::Error::other(CHANGED));
    }
    if let Some(expected) = stored.game {
        if directory_id(hidden)? != Some(expected) {
            return Err(io::Error::other(CHANGED));
        }
        fs::remove_dir_all(hidden)
            .map_err(|error| io::Error::other(format!("{}: {error}", hidden.display())))?;
    }
    if cover.is_some() && scan::cover(cover_path)? == cover {
        fs::remove_file(cover_path)?;
    }
    fs::remove_file(retired.join(format!("{id}.json")))?;
    fs::remove_file(receipt)?;
    fs::remove_dir(retired)
}

pub(super) fn store(
    root: &Path,
    games: &Path,
    review: Review,
    copies: Vec<Migrated>,
    disposition: Disposition,
) -> Result<Receipt, String> {
    let Review {
        preview,
        record_hash,
        cover,
        inventory,
        sessions: _sessions,
        ..
    } = review;
    let instances = root.join("instances");
    let removal_id = Uuid::now_v7().to_string();
    let bin = bin(root);
    let dir = bin.join(&removal_id);
    let hidden = hidden_game(games, &removal_id);
    let id = &preview.instance_id;
    let game = games.join(id);
    let cover_path = root.join("covers").join(id);
    let filename = format!("{id}.json");
    let stored = Stored {
        record_hash,
        game: directory_id(&game).map_err(message)?,
        receipt: Receipt {
            removal_id,
            preview,
            copies,
        },
    };
    if optional(&bin).map_err(message)?.is_none() {
        fs::create_dir(&bin).map_err(message)?;
        sync_dir(&instances).map_err(message)?;
    }
    fs::create_dir(&dir).map_err(message)?;
    let mut file = tempfile::NamedTempFile::new_in(&dir).map_err(message)?;
    serde_json::to_writer(&mut file, &stored).map_err(|e| e.to_string())?;
    file.as_file().sync_all().map_err(message)?;
    file.persist_noclobber(dir.join("receipt.json"))
        .map_err(|e| e.to_string())?;
    sync_dir(&dir).map_err(message)?;
    sync_dir(&bin).map_err(message)?;
    let live = instances.join(&filename);
    let held = dir.join(filename);
    if stored.game.is_some() {
        move_pair((&live, &held), (&game, &hidden)).map_err(message)?;
    } else {
        move_new(&live, &held).map_err(message)?;
    }
    // Check the tree actually moved, not just the last pre-rename snapshot.
    // A new save appearing at the boundary cancels even a completed rename.
    let verify_and_commit = || -> io::Result<Option<PathBuf>> {
        sync_dir(&dir)?;
        sync_dir(&instances)?;
        if stored.game.is_some() {
            sync_dir(games)?;
        }
        if directory_id(&hidden)? != stored.game
            || optional(&game)?.is_some()
            || scan::record(&dir, &stored.receipt.preview.instance_id)? != record_hash
            || scan::cover(&cover_path)? != cover
            || scan::inspect(&hidden, &stored.receipt.preview.worlds, None)? != inventory
        {
            return Err(io::Error::other(CHANGED));
        }
        match disposition {
            Disposition::Delete => commit(&dir, &stored.receipt.removal_id).map(Some),
            #[cfg(test)]
            Disposition::Legacy => Ok(None),
        }
    };
    let retired = match verify_and_commit() {
        Ok(retired) => retired,
        Err(error) => {
            let undo = if stored.game.is_some() {
                move_pair((&hidden, &game), (&held, &live))
            } else {
                move_new(&held, &live)
            };
            if let Err(rollback) = undo {
                return Err(format!(
                    "{error}; rollback failed: {rollback}. Recover from {}",
                    dir.display()
                ));
            }
            return Err(message(error));
        }
    };
    // No rollback from here: even a failed erase can have removed some saves.
    if let Some(retired) = retired {
        erase(&retired, &hidden, &stored, &cover_path, cover).map_err(|error| {
            format!(
                "Deletion committed, but cleanup failed for {}: {error}",
                retired.display()
            )
        })?;
    }
    Ok(stored.receipt)
}

fn valid(id: &str) -> bool {
    id.len() == 36 && Uuid::try_parse(id).is_ok()
}

fn load(dir: &Path, removal_id: &str) -> io::Result<Option<Stored>> {
    let path = dir.join("receipt.json");
    let Some(meta) = optional(&path)? else {
        return Ok(None);
    };
    if !meta.is_file() {
        return Err(io::Error::other("Invalid removal receipt"));
    }
    let stored: Stored = serde_json::from_reader(BufReader::new(worlds::open_file(&path, false)?))?;
    let id = &stored.receipt.preview.instance_id;
    if !valid(id) || stored.receipt.removal_id != removal_id {
        return Err(io::Error::other("Invalid removal identity"));
    }
    // A completed restore (or a failed first rename) leaves no held record.
    if optional(&dir.join(format!("{id}.json")))?.is_none() {
        return Ok(None);
    }
    if scan::record(dir, id)? != stored.record_hash {
        return Err(io::Error::other("The quarantined instance record changed"));
    }
    Ok(Some(stored))
}

// Snapshot under the shared lock, then let each restore revalidate under its
// own exclusive lock. A damaged receipt must not strand the other instances.
fn legacy_entries(
    root: &Path,
    mut blocked: Option<&mut Vec<String>>,
) -> Result<Vec<Receipt>, String> {
    let mut entries = Vec::new();
    let bin = bin(root);
    if optional(&bin).map_err(message)?.is_none() {
        return Ok(entries);
    }
    let _storage = storage(root, false)?;
    for item in fs::read_dir(bin).map_err(message)? {
        let item = item.map_err(message)?;
        let name = item.file_name();
        let Some(id) = name.to_str().filter(|id| valid(id)) else {
            continue;
        };
        match load(&item.path(), id) {
            Ok(Some(stored)) => entries.push(stored.receipt),
            Ok(None) => (),
            Err(error) => match &mut blocked {
                Some(ids) => ids.push(id.to_owned()),
                None => return Err(message(error)),
            },
        }
    }
    entries.sort_unstable_by(|a, b| b.removal_id.cmp(&a.removal_id));
    Ok(entries)
}

/// Legacy removals and interrupted, uncommitted moves, newest first.
pub fn removed(root: &Path) -> Result<Vec<Receipt>, String> {
    legacy_entries(root, None)
}

/// Return legacy instances to Archived without activating them. Successful
/// moves consume the held record, so reopening the archive retries only failures.
pub fn merge_archive(root: &Path) -> Result<(bool, Vec<String>), String> {
    let mut blocked = Vec::new();
    let mut changed = false;
    for entry in legacy_entries(root, Some(&mut blocked))? {
        match restore(root, &entry.removal_id) {
            Ok(_) => changed = true,
            Err(_) => blocked.push(entry.preview.name),
        }
    }
    Ok((changed, blocked))
}

/// Restore the exact archived record and game. Never roll back the destination
/// copies or replace a new instance, game directory or backup.
pub fn restore(root: &Path, removal_id: &str) -> Result<Receipt, String> {
    if !valid(removal_id) {
        return Err("Invalid removal ID".into());
    }
    let _storage = storage(root, true)?;
    let games = games(root)?;
    let instances = root.join("instances");
    let _library = library::lock(&instances).map_err(message)?;
    let dir = bin(root).join(removal_id);
    let stored = load(&dir, removal_id)
        .map_err(message)?
        .ok_or("No such removed instance")?;
    let id = &stored.receipt.preview.instance_id;
    let row = library::removal_instance(&dir, id)?;
    let filename = format!("{id}.json");
    let live = instances.join(&filename);
    let held = dir.join(filename);
    if !row.archived
        || migration::legacy_player(root, &row)?
        || optional(&live).map_err(message)?.is_some()
    {
        return Err("Cannot restore over an existing or legacy temporary instance".into());
    }
    let game = games.join(id);
    let hidden = hidden_game(&games, removal_id);
    let live_id = directory_id(&game).map_err(message)?;
    let hidden_id = directory_id(&hidden).map_err(message)?;
    if hidden_id.is_some() && hidden_id == stored.game && live_id.is_none() {
        let _guard = idle(root, &hidden, id)?;
        move_pair((&hidden, &game), (&held, &live)).map_err(message)?;
    } else if hidden_id.is_none() && live_id == stored.game {
        // No game was ever created, or the process exited between renames.
        let _guard = idle(root, &game, id)?;
        move_new(&held, &live).map_err(message)?;
    } else {
        return Err("Cannot verify the original game directory or its destination".into());
    }
    Ok(stored.receipt)
}
