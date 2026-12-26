use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const CHANGED: &str = "The mod files changed. Review the replacement again.";
const UNDO: &str = ".dimensions-undo.json";

#[derive(Serialize, Deserialize)]
struct Jar {
    name: String,
    hash: String,
}
#[derive(Serialize, Deserialize)]
struct Record {
    backup: String,
    old: Jar,
    added: Vec<Jar>,
}

fn regular(path: &Path, dir: bool) -> io::Result<fs::Metadata> {
    let m = path.symlink_metadata()?;
    #[cfg(windows)]
    if std::os::windows::fs::MetadataExt::file_attributes(&m) & 0x400 != 0 {
        return Err(io::Error::other(CHANGED));
    }
    if !(if dir { m.is_dir() } else { m.is_file() }) {
        return Err(io::Error::other(CHANGED));
    }
    Ok(m)
}
fn hash(path: &Path) -> io::Result<String> {
    let len = regular(path, false)?.len();
    if len > 256 * 1024 * 1024 {
        return Err(io::Error::other(CHANGED));
    }
    let mut sha = Sha512::new();
    if io::copy(&mut File::open(path)?.take(len + 1), &mut sha)? != len {
        return Err(io::Error::other(CHANGED));
    }
    Ok(format!("{:x}", sha.finalize()))
}
fn check_name(name: &str) -> io::Result<()> {
    if name.starts_with('.')
        || !name.ends_with(".jar")
        || name.contains(['/', '\\', ':', '\0'])
        || name.len() > 255
    {
        return Err(io::Error::other(CHANGED));
    }
    Ok(())
}
impl Jar {
    fn checked(&self, dir: &Path) -> io::Result<PathBuf> {
        check_name(&self.name)?;
        let path = dir.join(&self.name);
        if hash(&path)? != self.hash {
            return Err(io::Error::other(CHANGED));
        }
        Ok(path)
    }
}

// Link first, then unlink. Never overwrite an intervening file, even during recovery.
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    if let Err(e) = fs::remove_file(from) {
        fs::remove_file(to)?;
        return Err(e);
    }
    Ok(())
}
fn transact(
    remove: &[(PathBuf, PathBuf)],
    add: &[(PathBuf, PathBuf)],
    commit: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let mut moved = Vec::new();
    let result = (|| {
        for (from, to) in remove.iter().chain(add) {
            move_new(from, to)?;
            moved.push((from, to));
        }
        commit()
    })();
    if let Err(error) = result {
        let mut failures = Vec::new();
        for (from, to) in moved.into_iter().rev() {
            if let Err(e) = move_new(to, from) {
                failures.push(format!("{}: {e}", to.display()));
            }
        }
        if failures.is_empty() {
            return Err(error);
        }
        return Err(io::Error::other(format!(
            "{error}; recovery required at {}",
            failures.join(", ")
        )));
    }
    Ok(())
}

pub(crate) fn replace(
    game: &Path,
    old: &Path,
    old_sha512: &str,
    staged: Vec<(NamedTempFile, PathBuf)>,
) -> Result<(), String> {
    replace_inner(game, old, old_sha512, staged).map_err(|e| e.to_string())
}
fn replace_inner(
    game: &Path,
    old: &Path,
    old_sha512: &str,
    staged: Vec<(NamedTempFile, PathBuf)>,
) -> io::Result<()> {
    let mods = game.join("mods");
    regular(&mods, true)?;
    let name = |p: &Path| -> io::Result<String> {
        if p.parent() != Some(mods.as_path()) {
            return Err(io::Error::other(CHANGED));
        }
        let n = p
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| io::Error::other(CHANGED))?;
        check_name(n)?;
        Ok(n.to_owned())
    };
    let original = Jar {
        name: name(old)?,
        hash: old_sha512.into(),
    };
    let mut added = Vec::new();
    let mut publish = Vec::new();
    for (tmp, path) in &staged {
        added.push(Jar {
            name: name(path)?,
            hash: hash(tmp.path())?,
        });
        publish.push((tmp.path().to_owned(), path.clone()));
    }
    let backup = uuid::Uuid::now_v7().to_string();
    let dir = game.join(".dimensions-backups");
    if !dir.try_exists()? {
        fs::create_dir(&dir)?;
    }
    regular(&dir, true)?;
    let record = Record {
        backup,
        old: original,
        added,
    };
    let mut receipt = NamedTempFile::new_in(game)?;
    receipt.write_all(&serde_json::to_vec(&record)?)?;
    receipt.as_file().sync_all()?;
    let path = dir.join(&record.backup);
    let source = record.old.checked(&mods)?;
    fs::create_dir(&path)?;
    let result = transact(&[(source, path.join(&record.old.name))], &publish, || {
        receipt.persist(game.join(UNDO)).map_err(|e| e.error)?;
        Ok(())
    });
    if result.is_err() {
        let _ = fs::remove_dir(path);
    }
    result
}

pub fn available(game: &Path) -> bool {
    regular(&game.join(UNDO), false).is_ok()
}
pub fn undo(game: &Path) -> Result<(), String> {
    undo_inner(game).map_err(|e| e.to_string())
}
fn undo_inner(game: &Path) -> io::Result<()> {
    let receipt = game.join(UNDO);
    if regular(&receipt, false)?.len() > 128 * 1024 {
        return Err(io::Error::other(CHANGED));
    }
    let record: Record = serde_json::from_reader(File::open(&receipt)?.take(128 * 1024))?;
    if record.added.is_empty()
        || record.added.len() > 64
        || uuid::Uuid::parse_str(&record.backup).is_err()
    {
        return Err(io::Error::other(CHANGED));
    }
    let mods = game.join("mods");
    let backups = game.join(".dimensions-backups");
    let backup = backups.join(record.backup);
    for dir in [&mods, &backups, &backup] {
        regular(dir, true)?;
    }
    let source = record.old.checked(&backup)?;
    let mut remove = Vec::new();
    for (i, jar) in record.added.iter().enumerate() {
        remove.push((jar.checked(&mods)?, backup.join(format!("replaced-{i}"))));
    }
    transact(&remove, &[(source, mods.join(record.old.name))], || {
        fs::remove_file(receipt)
    })?;
    for (_, saved) in remove {
        let _ = fs::remove_file(saved);
    }
    let _ = fs::remove_dir(backup);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rollback_on_late_collision_and_undo_only_unchanged_files() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let mods = game.join("mods");
        fs::create_dir(&mods).unwrap();
        let old = mods.join("main.jar");
        let dep = mods.join("dep.jar");
        fs::write(&old, "old").unwrap();
        let digest = hash(&old).unwrap();
        let stage = || {
            [(&old, "new"), (&dep, "dep")]
                .into_iter()
                .map(|(p, data)| {
                    let mut file = NamedTempFile::new_in(&mods).unwrap();
                    file.write_all(data.as_bytes()).unwrap();
                    (file, p.clone())
                })
                .collect()
        };
        fs::write(&dep, "user").unwrap();
        assert!(replace(game, &old, &digest, stage()).is_err());
        assert_eq!(fs::read(&old).unwrap(), b"old");
        assert_eq!(fs::read(&dep).unwrap(), b"user");
        assert!(!available(game));
        fs::remove_file(&dep).unwrap();
        replace(game, &old, &digest, stage()).unwrap();
        assert!(available(game));
        fs::write(&dep, "user").unwrap();
        assert!(undo(game).is_err());
        assert_eq!(fs::read(&old).unwrap(), b"new");
        assert_eq!(fs::read(&dep).unwrap(), b"user");
        fs::write(&dep, "dep").unwrap();
        undo(game).unwrap();
        assert_eq!(fs::read(old).unwrap(), b"old");
        assert!(!dep.exists());
        assert!(!available(game));
    }
}
