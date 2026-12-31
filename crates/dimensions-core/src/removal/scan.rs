use super::{CHANGED, World, quarantine};
use crate::worlds;
use flate2::bufread::GzDecoder;
use sha2::{Digest, Sha256};
use std::{
    ffi::OsString,
    fs::{self, File, Metadata},
    io::{self, BufRead, BufReader, Read},
    path::Path,
    time::UNIX_EPOCH,
};

pub(super) fn field(hash: &mut Sha256, bytes: &[u8]) {
    hash.update((bytes.len() as u64).to_le_bytes());
    hash.update(bytes);
}

fn stamp(hash: &mut Sha256, meta: &Metadata) -> io::Result<()> {
    hash.update([u8::from(meta.is_dir())]);
    hash.update(meta.len().to_le_bytes());
    let modified = meta
        .modified()?
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?;
    hash.update(modified.as_nanos().to_le_bytes());
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        hash.update(meta.dev().to_le_bytes());
        hash.update(meta.ino().to_le_bytes());
        hash.update(meta.ctime().to_le_bytes());
        hash.update(meta.ctime_nsec().to_le_bytes());
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        hash.update(meta.creation_time().to_le_bytes());
    }
    Ok(())
}

fn file_digest(path: &Path, meta: &Metadata) -> io::Result<[u8; 32]> {
    let mut input = worlds::open_file(path, false)?.take(meta.len().saturating_add(1));
    let mut hash = Sha256::new();
    if !meta.is_file() || io::copy(&mut input, &mut hash)? != meta.len() {
        return Err(io::Error::other(CHANGED));
    }
    Ok(hash.finalize().into())
}

pub(super) fn cover(path: &Path) -> io::Result<Option<[u8; 32]>> {
    let Some(meta) = super::optional(path)? else {
        return Ok(None);
    };
    if !meta.is_file() {
        return Err(invalid(path));
    }
    let mut hash = Sha256::new();
    stamp(&mut hash, &meta)?;
    Ok(Some(hash.finalize().into()))
}

pub(super) fn record(dir: &Path, id: &str) -> io::Result<[u8; 32]> {
    let path = dir.join(format!("{id}.json"));
    file_digest(&path, &worlds::metadata(&path)?)
}

fn children(dir: &Path) -> io::Result<Vec<OsString>> {
    let mut names = fs::read_dir(dir)?
        .map(|item| item.map(|entry| entry.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    names.sort_unstable();
    Ok(names)
}

fn invalid(path: &Path) -> io::Error {
    io::Error::other(format!(
        "Cannot safely identify the save at {}",
        path.display()
    ))
}

// The library deliberately falls back to the folder name for damaged NBT. A
// destructive decision needs a readable name *and* a complete root compound.
fn validate_level(path: &Path, expected: &str) -> io::Result<()> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let meta = worlds::metadata(path)?;
    if !meta.is_file()
        || meta.len() > LIMIT
        || worlds::level_name(path).as_deref() != Some(expected)
    {
        return Err(invalid(path));
    }
    let mut decoder = GzDecoder::new(BufReader::new(worlds::open_file(path, false)?.take(LIMIT)));
    let mut bytes = Vec::new();
    decoder.by_ref().take(LIMIT + 1).read_to_end(&mut bytes)?;
    let mut data = bytes.as_slice();
    if data.len() as u64 > LIMIT
        || !decoder.into_inner().fill_buf()?.is_empty()
        || worlds::byte(&mut data) != Some(10)
        || worlds::string(&mut data).is_none()
        || worlds::skip(&mut data, 10, 0).is_none()
        || !data.is_empty()
    {
        return Err(invalid(path));
    }
    Ok(())
}

fn walk(
    dir: &Path,
    depth: usize,
    visit: &mut impl FnMut(&Path, &Metadata, usize) -> io::Result<bool>,
) -> io::Result<()> {
    if depth > 64 {
        return Err(io::Error::other(
            "Instance folder nesting exceeds 64 levels",
        ));
    }
    for name in children(dir)? {
        let path = dir.join(name);
        let meta = worlds::metadata(&path)?;
        if visit(&path, &meta, depth)? && meta.is_dir() {
            walk(&path, depth + 1, visit)?;
        }
    }
    Ok(())
}

// After rename, compare the same inventory without reopening native lock files.
pub(super) fn inspect(
    game: &Path,
    worlds: &[World],
    mut sessions: Option<&mut Vec<File>>,
) -> io::Result<[u8; 32]> {
    let mut hash = Sha256::new();
    let Some((device, file)) = quarantine::directory_id(game)? else {
        if !worlds.is_empty() {
            return Err(io::Error::other(CHANGED));
        }
        return Ok(hash.finalize().into());
    };
    // Renaming the game changes the directory's ctime, not its identity.
    hash.update(device.to_le_bytes());
    hash.update(file.to_le_bytes());
    let saves = game.join("saves");
    let mut seen = 0;
    walk(game, 0, &mut |path, meta, depth| {
        #[cfg(unix)]
        if std::os::unix::fs::MetadataExt::dev(meta) != device {
            return Err(invalid(path));
        }
        let relative = path.strip_prefix(game).map_err(io::Error::other)?;
        field(&mut hash, relative.as_os_str().as_encoded_bytes());
        stamp(&mut hash, meta)?;
        // Backups need not be playable, but must still be safe to erase.
        if relative.starts_with("backups") {
            return Ok(true);
        }
        let name = path.file_name().unwrap();
        if path == saves && !meta.is_dir() {
            return Err(invalid(path));
        }
        if depth == 1 && path.starts_with(&saves) {
            let Some(world) = worlds.get(seen) else {
                return Err(invalid(path));
            };
            if !meta.is_dir() || name != world.folder.as_str() {
                return Err(invalid(path));
            }
            seen += 1;
            if let Some(guards) = &mut sessions {
                guards.push(crate::runtime::world_lease::write(path)?);
                if let Some(file) = worlds::lock_session(&path.join("session.lock"))? {
                    guards.push(file);
                }
                validate_level(&path.join("level.dat"), &world.name)?;
            }
        }
        if (name.eq_ignore_ascii_case("level.dat") || name.eq_ignore_ascii_case("level.dat_old"))
            && !(depth == 2 && path.starts_with(&saves) && meta.is_file())
        {
            return Err(invalid(path));
        }
        Ok(true)
    })?;
    if seen != worlds.len() {
        return Err(io::Error::other(CHANGED));
    }
    Ok(hash.finalize().into())
}

// Match every relative path, type and file digest, including empty directories
// and mod-specific files. Only the source's top-level Java lock is not copied.
fn manifest(dir: &Path, source: bool, mut contents: Option<&mut Sha256>) -> io::Result<[u8; 32]> {
    // Publishing renames only the top directory, changing its Unix ctime.
    // Pin its native identity instead; keep full stamps for every child.
    let (device, file) = quarantine::directory_id(dir)?.ok_or_else(|| invalid(dir))?;
    let meta = worlds::metadata(dir)?;
    let mut hash = Sha256::new();
    hash.update(device.to_le_bytes());
    hash.update(file.to_le_bytes());
    for time in [meta.modified()?, meta.created().unwrap_or(UNIX_EPOCH)] {
        hash.update(
            time.duration_since(UNIX_EPOCH)
                .map_err(io::Error::other)?
                .as_nanos()
                .to_le_bytes(),
        );
    }
    walk(dir, 0, &mut |path, meta, depth| {
        if depth == 0 && path.file_name().unwrap() == "session.lock" {
            if source && meta.is_file() {
                return Ok(false);
            }
            return Err(io::Error::other(CHANGED));
        }
        let relative = path
            .strip_prefix(dir)
            .map_err(io::Error::other)?
            .as_os_str()
            .as_encoded_bytes();
        field(&mut hash, relative);
        stamp(&mut hash, meta)?;
        if let Some(data) = &mut contents {
            field(data, relative);
            data.update([u8::from(meta.is_dir())]);
            if meta.is_file() {
                data.update(file_digest(path, meta)?);
            } else if !source {
                crate::swap::sync_dir(path)?;
            }
        }
        Ok(true)
    })?;
    if !source && contents.is_some() {
        crate::swap::sync_dir(dir)?;
    }
    Ok(hash.finalize().into())
}

pub(super) fn verify_copy(source: &Path, destination: &Path) -> io::Result<(String, [u8; 32])> {
    let mut original = Sha256::new();
    let mut copied = Sha256::new();
    manifest(source, true, Some(&mut original))?;
    let snapshot = manifest(destination, false, Some(&mut copied))?;
    let digest = original.finalize();
    if copied.finalize() != digest {
        return Err(io::Error::other(format!(
            "World copy verification failed: {}",
            destination.display()
        )));
    }
    Ok((format!("{digest:x}"), snapshot))
}

pub(super) fn unchanged(destination: &Path, snapshot: [u8; 32]) -> io::Result<bool> {
    Ok(manifest(destination, false, None)? == snapshot)
}
