use super::{Instance, Loader, change, load, metadata, scan, valid_id};
use crate::{preferences, runtime};
use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

mod recovery;
#[cfg(test)]
mod tests;

const COPY: &str = "Cannot confirm this instance is free of worlds. Change the version in an independent copy instead.";
const INACTIVE: &str = "Select an active, non-development instance";

#[derive(PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Profile {
    version: String,
    loader: Loader,
}

impl Profile {
    fn matches(&self, row: &Instance) -> bool {
        self.version == row.version && self.loader == row.loader
    }
}

pub fn change_version(
    root: &Path,
    id: &str,
    version: String,
    loader: Loader,
) -> Result<Instance, String> {
    switch(
        root,
        id,
        Some(Profile { version, loader }),
        crate::prepare_instance,
    )
}

pub fn undo_version(root: &Path, id: &str) -> Result<Instance, String> {
    switch(root, id, None, crate::prepare_instance)
}

pub fn can_undo_version(root: &Path, id: &str) -> Result<bool, String> {
    let record = load(&root.join("instances"), id)?;
    Ok(record.previous_profile.is_some()
        && !record.instance.archived
        && !record.instance.development
        && regular_instance(root, id)?
        && safe_game(&game_path(root, id)?, None))
}

// A malformed development marker must not turn a temporary player into a regular instance.
fn regular_instance(root: &Path, id: &str) -> Result<bool, String> {
    let marker = root.join("development").join(format!("{id}.json"));
    match preferences::checked_metadata(&marker) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(e.to_string()),
        Ok(_) => Ok(false),
    }
}

// Unlike runtime::game_dir, a safety probe must not create or follow the game directory.
fn game_path(root: &Path, id: &str) -> Result<PathBuf, String> {
    let games = preferences::load(root)
        .map_err(|e| format!("{COPY} {e}"))?
        .games;
    let games = if games.is_empty() {
        root.join("games")
    } else {
        games.into()
    };
    Ok(games.join(id))
}

fn optional(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        result => result.map(Some),
    }
}

fn safe_game(game: &Path, guard: Option<&fs::File>) -> bool {
    match optional(game) {
        Ok(None) => return guard.is_none(),
        Ok(Some(meta)) if meta.is_dir() => (),
        _ => return false,
    }
    match optional(&game.join("runtime.lock")) {
        Ok(None) if guard.is_none() => (),
        Ok(Some(meta)) if meta.is_file() => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.nlink() != 1
                    || guard.is_some_and(|file| {
                        !file
                            .metadata()
                            .is_ok_and(|lock| lock.dev() == meta.dev() && lock.ino() == meta.ino())
                    })
                {
                    return false;
                }
            }
        }
        _ => return false,
    }
    // worlds::list intentionally skips unrecognised and incomplete saves. Even one
    // such entry makes both an in-place change and a rollback unsafe.
    ["saves", "backups"].iter().all(|name| {
        let path = game.join(name);
        match optional(&path) {
            Ok(None) => true,
            Ok(Some(meta)) if meta.is_dir() => {
                fs::read_dir(path).is_ok_and(|mut d| d.next().is_none())
            }
            _ => false,
        }
    }) && crate::migration::preserve_unknown_world(game, 0).is_ok()
}

fn switch(
    root: &Path,
    id: &str,
    requested: Option<Profile>,
    prepare: impl FnOnce(&Path, &str, &Loader) -> Result<(), String>,
) -> Result<Instance, String> {
    if !valid_id(id) || !regular_instance(root, id)? {
        return Err(INACTIVE.into());
    }
    let game = game_path(root, id)?;
    if !safe_game(&game, None) {
        return Err(COPY.into());
    }
    let guard = runtime::instance_lock(root, id)?;
    let check_game = || -> Result<(), String> {
        if game_path(root, id)? != game || !safe_game(&game, Some(&guard)) {
            return Err(COPY.into());
        }
        Ok(())
    };
    let instances = root.join("instances");
    let before = load(&instances, id)?;
    if before.instance.archived || before.instance.development {
        return Err(INACTIVE.into());
    }
    let undo = requested.is_none();
    let target = requested
        .or(before.previous_profile)
        .ok_or("No version change to undo")?;
    if target.matches(&before.instance) {
        return runtime::instance(root, id);
    }
    target.loader.validate()?;
    prepare(&root.join("runtime"), &target.version, &target.loader)?;
    check_game()?;

    let original = Profile {
        version: before.instance.version,
        loader: before.instance.loader,
    };
    let recovery = recovery::stage(&game, &original)
        .map_err(|e| format!("Cannot back up mods and settings: {e}"))?;
    // Downloads and file copies must not hold the library lock. Merge only the profile
    // into the latest record, including any intervening edits to launch preferences.
    let mut superseded = false;
    let mut result = change(&instances, id, |record| {
        let row = &mut record.instance;
        if row.archived || row.development || !regular_instance(root, id)? {
            return Err(INACTIVE.into());
        }
        if !original.matches(row) || (undo && record.previous_profile.as_ref() != Some(&target)) {
            return Err("The instance version changed. Review it again.".into());
        }
        if !row.java.path.is_empty()
            && crate::manifest::java_major(&row.version)
                != crate::manifest::java_major(&target.version)
        {
            return Err("Clear the instance Java override before changing Java versions, or make an independent copy.".into());
        }
        row.java.validate(
            crate::manifest::java_major(&target.version).ok_or("Unsupported Minecraft version")?,
        )?;
        // A later pin in another record supersedes this flag without rewriting it.
        if row.pinned {
            scan(&instances, |other| {
                superseded |= other.pin_order > record.pin_order
            })?;
        }
        check_game()?;
        if let Some(backup) = recovery {
            backup
                .publish()
                .map_err(|e| format!("Cannot save version backup: {e}"))?;
        }
        row.version = target.version;
        row.loader = target.loader;
        record.previous_profile = (!undo).then_some(original);
        Ok(())
    })?;
    result.pinned &= !superseded;
    Ok(result)
}
