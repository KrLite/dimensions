use super::{
    CHANGED, Stage, StagedWorld, Stamp, directory, lock_native, metadata, session, session_stamp,
    valid_folder,
};
use crate::{
    assets::{self, Kind, Pack},
    preferences::checked_metadata,
};
use std::{
    fs::{self, File},
    io::{self, ErrorKind},
    path::{Path, PathBuf},
};

pub fn list_datapacks(game: &Path, folder: &str) -> Result<Vec<Pack>, String> {
    let save = Save::open(game, folder).map_err(|e| e.to_string())?;
    if save.packs.is_none() {
        return Ok(Vec::new());
    }
    assets::scan_dir(&save.dir, Kind::Data).map_err(|e| e.to_string())
}

pub fn download_datapack(
    game: &Path,
    folder: &str,
    fetch: impl FnOnce() -> Result<PathBuf, String>,
) -> Result<(), String> {
    let save = Save::open(game, folder).map_err(|e| e.to_string())?;
    let stamp = metadata(&save.world)
        .and_then(Stamp::new)
        .map_err(|e| e.to_string())?;
    let source = fetch()?;
    metadata(&save.world)
        .and_then(|current| stamp.check(current))
        .and_then(|_| save.check())
        .and_then(|_| save.install(&source))
        .map_err(|e| e.to_string())
}

pub fn import_datapack(game: &Path, folder: &str, source: &Path) -> Result<(), String> {
    Save::open(game, folder)
        .and_then(|save| save.install(source))
        .map_err(|e| e.to_string())
}

pub fn toggle_datapack(game: &Path, folder: &str, name: &str) -> Result<(), String> {
    Save::open(game, folder)
        .and_then(|save| save.toggle(name))
        .map_err(|e| e.to_string())
}

fn pack_directory(dir: &Path) -> io::Result<Option<Stamp>> {
    match metadata(dir) {
        Ok(meta) if meta.is_dir() => Stamp::new(meta).map(Some),
        Ok(_) => Err(io::Error::other("Not a datapacks folder")),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

struct Save<'a> {
    game: &'a Path,
    folder: &'a str,
    world: PathBuf,
    level: Stamp,
    dir: PathBuf,
    packs: Option<Stamp>,
}

impl<'a> Save<'a> {
    fn open(game: &'a Path, folder: &'a str) -> io::Result<Self> {
        if !valid_folder(folder) {
            return Err(io::Error::other("Invalid world folder"));
        }
        let world = game.join("saves").join(folder);
        directory(&world)?;
        let level_path = world.join("level.dat");
        let level = Stamp::new(metadata(&level_path)?)?;
        if level.directory {
            return Err(io::Error::other("Missing world data"));
        }
        #[cfg(windows)]
        super::open_file(&level_path, false)?;
        let dir = world.join("datapacks");
        let packs = pack_directory(&dir)?;
        Ok(Self {
            game,
            folder,
            world,
            level,
            dir,
            packs,
        })
    }

    fn check(&self) -> io::Result<()> {
        directory(&self.world)?;
        self.level.check(metadata(&self.world.join("level.dat"))?)?;
        if pack_directory(&self.dir)? != self.packs {
            return Err(io::Error::other(CHANGED));
        }
        Ok(())
    }

    fn backup_then(&self, change: impl FnOnce() -> io::Result<()>) -> io::Result<()> {
        let _lease = crate::runtime::world_lease::write(&self.world)?;
        self.check()?;
        let path = self.world.join("session.lock");
        let existing = session(&path)?;
        let temporary = existing.is_none();
        // Restored worlds have no lock file. Reserve the same path Java uses,
        // without truncating a lock created between the lookup and create_new.
        let guard = match existing {
            Some(guard) => guard,
            None => {
                let file = File::create_new(&path)?;
                lock_native(&file)?;
                let stamp = Stamp::new(file.metadata()?)?;
                (file, stamp)
            }
        };
        let result = (|| {
            let snapshot = StagedWorld::new(&self.world, &self.game.join("backups"), Some(&guard))?;
            snapshot.publish(self.folder)?;
            self.check()?;
            if session_stamp(&path)?.as_ref() != Some(&guard.1) {
                return Err(io::Error::other(CHANGED));
            }
            change()
        })();
        // Don't unlink a replacement, or report failure after a committed move.
        if temporary && checked_metadata(&path).is_ok_and(|meta| guard.1.check(meta).is_ok()) {
            let _ = fs::remove_file(path);
        }
        result
    }

    fn install(&self, source: &Path) -> io::Result<()> {
        checked_metadata(source)?;
        let (name, input) = assets::open_zip(source)?;
        let target = assets::install_target(&self.dir, name)?;
        // Validate a private copy outside the save. If datapacks is missing,
        // publish the whole directory so no failed import leaves one behind.
        let stage = Stage::new(&self.game.join("saves"))?;
        let staged = stage.path().join(name);
        assets::copy_zip(&input, &File::create_new(&staged)?, Kind::Data)?;
        let file = Stamp::new(metadata(&staged)?)?;
        let parent = Stamp::new(metadata(stage.path())?)?;
        self.backup_then(|| {
            stage.check()?;
            parent.check(metadata(stage.path())?)?;
            file.check(metadata(&staged)?)?;
            if self.packs.is_some() {
                return super::move_new(&staged, &target);
            }
            if fs::read_dir(stage.path())?.nth(1).is_some() {
                return Err(io::Error::other(CHANGED));
            }
            super::move_new(stage.path(), &self.dir)
        })
    }

    fn toggle(&self, name: &str) -> io::Result<()> {
        let (source, target, meta) = assets::toggle_paths(&self.dir, name, Kind::Data)?;
        let file = Stamp::new(meta)?;
        self.backup_then(|| {
            file.check(metadata(&source)?)?;
            super::move_new(&source, &target)
        })
    }
}

#[cfg(test)]
mod tests;
