use super::{
    CHANGED, Entry, Snapshot, Stamp, checked_metadata, content, directory, ensure_output, metadata,
    open_file, separate_roots, session, valid_folder,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Read, Write},
    path::Path,
};

const MANIFEST: &str = "manifest.json";
const LIMIT: u64 = 64 * 1024 * 1024;
const INVALID: &str = "World backup failed integrity verification";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u8,
    folder: String,
    entries: Vec<Record>,
}

#[derive(Deserialize, Serialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase", deny_unknown_fields)]
enum Record {
    Directory {
        path: String,
    },
    File {
        path: String,
        bytes: u64,
        sha256: String,
    },
}

impl Record {
    fn new(relative: &Path, entry: &Entry) -> io::Result<Self> {
        let path = relative
            .to_str()
            .ok_or_else(|| io::Error::other("World entry is not UTF-8"))?;
        #[cfg(windows)]
        let path = path.replace('\\', "/");
        #[cfg(not(windows))]
        let path = path.to_owned();
        Ok(if entry.source.directory {
            Self::Directory { path }
        } else {
            let hash = entry
                .checksum
                .as_ref()
                .ok_or_else(|| io::Error::other(INVALID))?;
            Self::File {
                path,
                bytes: entry.source.len,
                sha256: format!("{hash:x}"),
            }
        })
    }
}

impl Manifest {
    fn write(root: &Path, folder: &str, snapshot: &Snapshot<'_>) -> io::Result<()> {
        let entries = snapshot
            .entries
            .iter()
            .filter(|(path, _)| !path.as_os_str().is_empty())
            .map(|(path, entry)| Record::new(path, entry))
            .collect::<io::Result<_>>()?;
        let manifest = Self {
            version: 1,
            folder: folder.to_owned(),
            entries,
        };
        let file = File::create_new(root.join(MANIFEST))?;
        let mut writer = BufWriter::new(&file);
        serde_json::to_writer(&mut writer, &manifest)?;
        writer.flush()?;
        file.sync_all()
    }

    fn read(root: &Path) -> io::Result<Self> {
        directory(root)?;
        for entry in fs::read_dir(root)? {
            let name = entry?.file_name();
            if name != MANIFEST && name != "world" {
                return Err(io::Error::other(INVALID));
            }
        }
        let path = root.join(MANIFEST);
        let stamp = Stamp::new(metadata(&path)?)?;
        if stamp.directory || stamp.len > LIMIT {
            return Err(io::Error::other(INVALID));
        }
        let file = open_file(&path, false)?;
        stamp.check(file.metadata()?)?;
        let result: Self = serde_json::from_reader(BufReader::new(file.take(stamp.len)))?;
        stamp.check(metadata(&path)?)?;
        if result.version != 1 || !valid_folder(&result.folder) {
            return Err(io::Error::other(INVALID));
        }
        Ok(result)
    }

    // Only the actual tree supplies paths for I/O. A manifest cannot select a
    // file outside the backup, omit a file, or list the same file twice.
    fn check(&self, snapshot: &Snapshot<'_>) -> io::Result<()> {
        if self.entries.len() + 1 != snapshot.entries.len() {
            return Err(io::Error::other(INVALID));
        }
        for (expected, (path, entry)) in self.entries.iter().zip(snapshot.entries.iter().skip(1)) {
            if *expected != Record::new(path, entry)? {
                return Err(io::Error::other(INVALID));
            }
        }
        Ok(())
    }
}

fn verify(root: &Path, folder: &str, snapshot: &Snapshot<'_>) -> io::Result<()> {
    let manifest = Manifest::read(root)?;
    if manifest.folder != folder {
        return Err(io::Error::other(CHANGED));
    }
    manifest.check(snapshot)
}

/// Return the full path of a new package containing manifest.json and world/.
pub fn backup_external(game: &Path, folder: &str, directory: &Path) -> Result<String, String> {
    if !valid_folder(folder) || directory.to_str().is_none() {
        return Err("Invalid world folder or backup location".into());
    }
    backup(game, folder, directory).map_err(|e| e.to_string())
}

fn backup(game: &Path, folder: &str, output: &Path) -> io::Result<String> {
    separate_roots(game, output)?;
    let world = game.join("saves").join(folder);
    directory(&world)?;
    let _lease = crate::runtime::world_lease::read(&world)?;
    let lock = session(&world.join("session.lock"))?;
    let staged = Snapshot::capture(&world, lock.as_ref())?.stage(output)?;
    let package = staged.stage.path();
    staged.stage.check()?;
    Manifest::write(package, folder, &staged.snapshot)?;
    let name = staged.publish_checked(folder, package, || {
        verify(package, folder, &staged.snapshot)
    })?;
    Ok(output.join(name).display().to_string())
}

/// Restore a package returned by backup_external, never an arbitrary save tree.
pub fn restore_external(game: &Path, directory: &Path) -> Result<String, String> {
    restore(game, directory).map_err(|e| e.to_string())
}

fn restore(game: &Path, package: &Path) -> io::Result<String> {
    separate_roots(game, package)?;
    let world = package.join("world");
    directory(&world)?;
    let _lease = crate::runtime::world_lease::read(&world)?;
    let lock = session(&world.join("session.lock"))?;
    let manifest = Manifest::read(package)?;
    let mut snapshot = Snapshot::capture(&world, lock.as_ref())?;
    for (relative, entry) in &mut snapshot.entries {
        if !entry.source.directory {
            let path = world.join(relative);
            entry.source.check(checked_metadata(&path)?)?;
            entry.checksum = Some(content(&path, &entry.source, io::sink())?);
        }
    }
    // Do not even create saves/ until the complete, possibly relocated package checks out.
    manifest.check(&snapshot)?;
    let folder = manifest.folder;
    drop(manifest.entries);
    snapshot.check_lock()?;
    let output = game.join("saves");
    ensure_output(&output)?;
    let staged = snapshot.stage(&output)?;
    staged.publish_checked(&folder, &staged.stage.path().join("world"), || {
        verify(package, &folder, &staged.snapshot)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worlds::{copy, tests::save};
    use std::path::PathBuf;
    use tempfile::tempdir;

    const REGION: &str = "region/r.0.0.mca";

    #[test]
    fn renamed_package_restores_to_an_independent_new_world_without_overwriting() {
        let game = tempdir().unwrap();
        let game = game.path();
        let outside = tempdir().unwrap();
        let world = save(game);
        fs::write(world.join("session.lock"), b"stale").unwrap();
        fs::write(world.join("region/session.lock"), b"data").unwrap();
        fs::write(world.join(MANIFEST), b"mod data").unwrap();
        fs::create_dir(world.join("empty")).unwrap();
        let occupied = outside.path().join("Valley");
        fs::write(&occupied, b"keep").unwrap();
        let package = PathBuf::from(backup_external(game, "Valley", outside.path()).unwrap());
        assert_eq!(package, outside.path().join("Valley (2)"));
        assert_eq!(fs::read(occupied).unwrap(), b"keep");
        assert!(!package.join("world/session.lock").exists());
        assert_eq!(fs::read(world.join("session.lock")).unwrap(), b"stale");
        fs::write(world.join(REGION), b"new save").unwrap();
        let moved = outside.path().join("moved");
        fs::rename(package, &moved).unwrap();
        fs::create_dir(game.join("saves/Valley (2)")).unwrap();
        let folder = restore_external(game, &moved).unwrap();
        assert_eq!(folder, "Valley (3)");
        let restored = game.join("saves").join(folder);
        assert_eq!(fs::read(restored.join(REGION)).unwrap(), b"original");
        assert_eq!(fs::read(restored.join(MANIFEST)).unwrap(), b"mod data");
        assert_eq!(
            fs::read(restored.join("region/session.lock")).unwrap(),
            b"data"
        );
        assert!(restored.join("empty").is_dir());
        assert!(!restored.join("session.lock").exists());
        fs::write(restored.join(REGION), b"modified").unwrap();
        assert_eq!(fs::read(world.join(REGION)).unwrap(), b"new save");
        assert_eq!(
            fs::read(moved.join("world").join(REGION)).unwrap(),
            b"original"
        );
        assert!(!game.join("saves/Valley (2)/level.dat").exists());
    }

    #[test]
    fn interrupted_backup_is_not_published_and_a_bad_manifest_cannot_commit() {
        let game = tempdir().unwrap();
        let world = save(game.path());
        let outside = tempdir().unwrap();
        let staged = Snapshot::capture(&world, None)
            .unwrap()
            .stage(outside.path())
            .unwrap();
        let package = staged.stage.path();
        Manifest::write(package, "Valley", &staged.snapshot).unwrap();
        fs::write(package.join(MANIFEST), b"{\"version\":1,").unwrap();
        assert!(
            staged
                .publish_checked("Valley", package, || {
                    verify(package, "Valley", &staged.snapshot)
                })
                .is_err()
        );
        drop(staged);
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        assert_eq!(fs::read(world.join(REGION)).unwrap(), b"original");
        assert!(!world.join("session.lock").exists());
    }

    #[test]
    fn interruption_after_content_verification_leaves_no_partial_save() {
        let game = tempdir().unwrap();
        let world = save(game.path());
        let target = tempdir().unwrap();
        let output = target.path().join("saves");
        let staged = super::super::StagedWorld::new(&world, &output, None).unwrap();
        let payload = staged.stage.path().join("world");
        let error = staged
            .publish_checked(
                "Valley",
                &payload,
                || Err(io::ErrorKind::Interrupted.into()),
            )
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        drop(staged);
        assert_eq!(fs::read_dir(output).unwrap().count(), 0);
        assert_eq!(fs::read(world.join(REGION)).unwrap(), b"original");
        assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"damaged");
    }

    #[test]
    fn rejects_changed_missing_extra_data_and_invalid_manifests_before_restore_writes() {
        let game = tempdir().unwrap();
        let world = save(game.path());
        let outside = tempdir().unwrap();
        let target = tempdir().unwrap();
        let package =
            PathBuf::from(backup_external(game.path(), "Valley", outside.path()).unwrap());
        let data = package.join("world");
        let region = data.join(REGION);
        let manifest = package.join(MANIFEST);
        let refused = || {
            assert!(restore_external(target.path(), &package).is_err());
            assert!(!target.path().join("saves").exists());
            assert_eq!(fs::read(world.join(REGION)).unwrap(), b"original");
        };
        fs::write(&region, b"tampered").unwrap();
        refused();
        fs::remove_file(&region).unwrap();
        refused();
        fs::write(&region, b"original").unwrap();
        fs::create_dir(data.join("unexpected")).unwrap();
        refused();
        fs::remove_dir(data.join("unexpected")).unwrap();
        fs::rename(&region, data.join("different")).unwrap();
        refused();
        fs::rename(data.join("different"), &region).unwrap();
        let bytes = fs::read(&manifest).unwrap();
        fs::remove_file(&manifest).unwrap();
        refused();
        fs::write(&manifest, &bytes[..bytes.len() / 2]).unwrap();
        refused();
        let mut doc: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        doc["folder"] = "../escape".into();
        fs::write(&manifest, doc.to_string()).unwrap();
        refused();
        doc["folder"] = "Valley".into();
        doc["entries"][0]["path"] = "../level.dat".into();
        fs::write(&manifest, doc.to_string()).unwrap();
        refused();
        fs::write(manifest, bytes).unwrap();
        assert_eq!(restore_external(target.path(), &package).unwrap(), "Valley");
    }

    #[test]
    fn native_locks_block_backup_trial_and_restore_without_writes() {
        let game = tempdir().unwrap();
        let outside = tempdir().unwrap();
        let target = tempdir().unwrap();
        let world = save(game.path());
        let lock = File::create_new(world.join("session.lock")).unwrap();
        lock.lock().unwrap();
        assert!(backup_external(game.path(), "Valley", outside.path()).is_err());
        assert!(copy(game.path(), "Valley", target.path(), "copy").is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        drop(lock);
        let package =
            PathBuf::from(backup_external(game.path(), "Valley", outside.path()).unwrap());
        let lock = File::create_new(package.join("world/session.lock")).unwrap();
        lock.lock().unwrap();
        assert!(restore_external(target.path(), &package).is_err());
        assert!(!target.path().join("saves").exists());
        assert_eq!(fs::read(world.join(REGION)).unwrap(), b"original");
        assert_eq!(
            fs::read(package.join("world").join(REGION)).unwrap(),
            b"original"
        );
    }

    #[test]
    fn equal_and_nested_roots_in_either_direction_are_rejected_before_writes() {
        let root = tempdir().unwrap();
        let game = root.path().join("game");
        let world = save(&game);
        for path in [root.path(), &game, &world, &world.join("region")] {
            assert!(backup_external(&game, "Valley", path).is_err());
            assert!(copy(&game, "Valley", path, "copy").is_err());
        }
        assert!(!root.path().join("saves").exists());
        assert!(!world.join("saves").exists());
        let outside = root.path().join("outside");
        fs::create_dir(&outside).unwrap();
        assert!(backup_external(&game, "../Valley", &outside).is_err());
        assert!(backup_external(&game, "Valley", &outside.join("..")).is_err());
        let package = PathBuf::from(backup_external(&game, "Valley", &outside).unwrap());
        for target in [&outside, &package, &package.join("world")] {
            assert!(restore_external(target, &package).is_err());
            assert!(!target.join("saves").exists());
        }
        assert_eq!(fs::read(world.join(REGION)).unwrap(), b"original");
    }

    #[cfg(unix)]
    #[test]
    fn linked_roots_manifest_payload_and_restore_destination_are_not_followed() {
        use std::os::unix::fs::symlink;
        let game = tempdir().unwrap();
        let world = save(game.path());
        let outside = tempdir().unwrap();
        let target = tempdir().unwrap();
        let alias = target.path().join("alias");
        symlink(outside.path(), &alias).unwrap();
        assert!(backup_external(game.path(), "Valley", &alias).is_err());
        assert_eq!(fs::read_dir(outside.path()).unwrap().count(), 0);
        let package =
            PathBuf::from(backup_external(game.path(), "Valley", outside.path()).unwrap());
        assert!(restore_external(game.path(), &alias.join("Valley")).is_err());
        for path in [package.join(MANIFEST), package.join("world").join(REGION)] {
            let moved = outside.path().join("elsewhere");
            fs::rename(&path, &moved).unwrap();
            symlink(&moved, &path).unwrap();
            assert!(restore_external(target.path(), &package).is_err());
            fs::remove_file(&path).unwrap();
            fs::hard_link(&moved, &path).unwrap();
            assert!(restore_external(target.path(), &package).is_err());
            fs::remove_file(&path).unwrap();
            fs::rename(moved, &path).unwrap();
        }
        assert!(!target.path().join("saves").exists());
        symlink(&world, target.path().join("saves")).unwrap();
        assert!(restore_external(target.path(), &package).is_err());
        assert!(!world.join("Valley").exists());
        assert_eq!(fs::read(world.join(REGION)).unwrap(), b"original");
    }
}
