use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

use super::{Game, MAX_PROFILE, MAX_VERSIONS, Profile, Versions};
use crate::preferences::checked_metadata;

pub(super) fn read(file: &Path) -> io::Result<Option<Vec<u8>>> {
    let meta = match checked_metadata(file) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    #[cfg(unix)]
    if meta.is_file() && std::os::unix::fs::MetadataExt::nlink(&meta) != 1 {
        return Err(io::Error::other("Unexpected shared Fabric profile file"));
    }
    if !meta.is_file() || meta.len() > MAX_PROFILE {
        return Err(io::Error::other("Invalid Fabric profile file"));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    File::open(file)?
        .take(MAX_PROFILE + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_PROFILE {
        return Err(io::Error::other("Oversized Fabric profile"));
    }
    Ok(Some(bytes))
}

// Bind cached data to the request, including games that share the same intermediary.
pub(super) fn profile<'a>(bytes: &'a [u8], game: Game<'_>, loader: &str) -> Option<Profile<'a>> {
    let profile: Profile<'_> = serde_json::from_slice(bytes).ok()?;
    (profile.game == game.id
        && profile.meta.valid(game, loader)
        && profile.loader.valid(super::LOADER, loader)
        && profile
            .intermediary
            .valid(super::INTERMEDIARY, game.mappings))
    .then_some(profile)
}

pub(super) fn store(file: &Path, profile: &Profile<'_>) -> io::Result<()> {
    let dir = file.parent().unwrap();
    match checked_metadata(dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => {
            fs::create_dir_all(dir)?;
            checked_metadata(dir)?;
        }
        result => {
            result?;
        }
    }
    let mut staged = NamedTempFile::new_in(dir)?;
    staged.write_all(&serde_json::to_vec(profile)?)?;
    staged.persist(file).map_err(|e| e.error)?;
    Ok(())
}

pub(super) fn versions(cache: &Path, game: Game<'_>) -> Result<Versions, String> {
    let dir = cache.join("fabric").join(game.id);
    let mut versions = Versions::new();
    match checked_metadata(&dir) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(versions),
        Err(e) => return Err(e.to_string()),
        Ok(_) => (),
    }
    for entry in fs::read_dir(dir)
        .map_err(|e| e.to_string())?
        .take(MAX_VERSIONS)
    {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if let Some(loader) = name.to_str().and_then(|s| s.strip_suffix(".json"))
            && let Some(key) = game.release(loader)
            && let Some(bytes) = read(&entry.path()).map_err(|e| e.to_string())?
            && profile(&bytes, game, loader).is_some()
        {
            versions.insert(key, loader.into());
        }
    }
    Ok(versions)
}
