use super::{CHANGED, World, message, optional, quarantine, scan};
use crate::{world_index, worlds};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, BufReader, ErrorKind},
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Copy {
    pub source_id: String,
    pub folder: String,
    pub sha256: String,
    pub snapshot: [u8; 32],
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Journal {
    source: String,
    target: String,
    copy: Copy,
}

fn directory(to: &Path, source_id: &str) -> PathBuf {
    // The index derives this ID from the native directory, not the save name.
    to.join(format!(".removal-{source_id}"))
}

fn available(saves: &Path, folder: &str) -> io::Result<String> {
    let mut name = folder.to_owned();
    let mut index = 1;
    loop {
        match saves.join(&name).symlink_metadata() {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(name),
            Err(e) => return Err(e),
            Ok(_) => (),
        }
        index += 1;
        let suffix = format!(" ({index})");
        name.clear();
        name.push_str(&folder[..folder.floor_char_boundary(255 - suffix.len())]);
        name.push_str(&suffix);
    }
}

fn load(dir: &Path) -> Result<Journal, String> {
    let configured = dir.join("configured.json");
    let path = if optional(&configured).map_err(message)?.is_some() {
        configured
    } else {
        dir.join("pending.json")
    };
    if !optional(&path)
        .map_err(message)?
        .is_some_and(|m| m.is_file() && m.len() <= 16 * 1024)
    {
        return Err("Invalid pending world migration".into());
    }
    let file = worlds::open_file(&path, false).map_err(message)?;
    serde_json::from_reader(BufReader::new(file)).map_err(|e| e.to_string())
}

pub(super) fn publish(game: &Path, to: &Path, world: &World) -> Result<Copy, String> {
    let dir = directory(to, &world.id);
    let saves = to.join("saves");
    let source = game.join("saves").join(&world.folder);
    let source_id = game.file_name().and_then(|s| s.to_str()).ok_or(CHANGED)?;
    let target_id = to.file_name().and_then(|s| s.to_str()).ok_or(CHANGED)?;
    let staged = dir.join("saves").join(&world.folder);
    let copy = if optional(&dir).map_err(message)?.is_some() {
        let Journal {
            source: from,
            target,
            copy,
        } = load(&dir)?;
        if from != source_id
            || target != target_id
            || copy.source_id != world.id
            || !worlds::valid_folder(&copy.folder)
        {
            return Err("Invalid pending world migration identity".into());
        }
        // A crash may have left the world on either side of the exclusive rename.
        let published = saves.join(&copy.folder);
        let ready = optional(&staged).map_err(message)?.is_none();
        let path = if ready { &published } else { &staged };
        let (digest, snapshot) = scan::verify_copy(&source, path).map_err(message)?;
        if digest != copy.sha256 || snapshot != copy.snapshot {
            return Err(format!(
                "Pending world migration changed: {}",
                path.display()
            ));
        }
        if ready {
            return Ok(copy);
        }
        copy
    } else {
        // Never expose a save before its identity, content and exact final name
        // are recoverable, even if the process stops before index publication.
        let temp = tempfile::tempdir_in(to).map_err(message)?;
        let folder = worlds::copy(game, &world.folder, temp.path(), "copy")?;
        let (sha256, snapshot) =
            scan::verify_copy(&source, &temp.path().join("saves").join(folder)).map_err(message)?;
        let journal = Journal {
            source: source_id.into(),
            target: target_id.into(),
            copy: Copy {
                source_id: world.id.clone(),
                folder: available(&saves, &world.folder).map_err(message)?,
                sha256,
                snapshot,
            },
        };
        let file = File::create_new(temp.path().join("pending.json")).map_err(message)?;
        serde_json::to_writer(&file, &journal).map_err(|e| e.to_string())?;
        file.sync_all().map_err(message)?;
        drop(file);
        #[cfg(unix)]
        File::open(temp.path())
            .and_then(|d| d.sync_all())
            .map_err(message)?;
        quarantine::move_new(temp.path(), &dir).map_err(message)?;
        let _ = temp.keep();
        #[cfg(unix)]
        File::open(to).and_then(|d| d.sync_all()).map_err(message)?;
        journal.copy
    };
    let published = saves.join(&copy.folder);
    if optional(&published).map_err(message)?.is_some() {
        return Err(CHANGED.into());
    }
    quarantine::move_new(&staged, &published).map_err(message)?;
    if !scan::unchanged(&published, copy.snapshot).map_err(message)? {
        return Err(CHANGED.into());
    }
    Ok(copy)
}

// A later failure may leave the index committed. Don't overwrite changes to
// ownership on retry: confirm will check the current settings before removal.
pub(super) fn configure(
    root: &Path,
    to: &Path,
    target: &str,
    source_id: &str,
    id: &str,
) -> Result<(), String> {
    let dir = directory(to, source_id);
    let configured = dir.join("configured.json");
    if optional(&configured).map_err(message)?.is_none() {
        world_index::configure(root, id, true, Some(target.into()))?;
        quarantine::move_new(&dir.join("pending.json"), &configured).map_err(message)?;
    }
    Ok(())
}

// The receipt now owns the record. Never recursively clean a pending directory
// or touch the published save, even if cleanup was interrupted.
pub(super) fn finish(to: &Path, source_id: &str) {
    let dir = directory(to, source_id);
    let path = dir.join("configured.json");
    if let Ok(Some(meta)) = optional(&path)
        && meta.is_file()
    {
        let _ = fs::remove_file(path);
        let _ = fs::remove_dir(dir.join("saves"));
        let _ = fs::remove_dir(dir);
    }
}
