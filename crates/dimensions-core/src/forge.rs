use crate::{
    download::{self, Artifact, Progress},
    library::{Instance, Loader},
    loader_catalog,
    manifest::{self, cache},
    neo_patch::Job,
};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    sync::{LazyLock, atomic::AtomicBool},
};
use zip::ZipArchive;

mod launch;
mod patch;
mod profile;
#[cfg(test)]
mod tests;

pub(crate) use launch::{MAIN, game_args, jvm};

const GAME: &str = "1.20.1";
pub const VERSION: &str = "1.20.1-47.4.32";
const MAVEN: &str = "https://maven.minecraftforge.net/";
const METADATA: &str =
    "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml";
const CATALOG: &str = "libraries/net/minecraftforge/forge/maven-metadata.xml";
const MAX_INSTALLER: u64 = 16 * 1024 * 1024;
const INVALID: &str = "Unsupported Forge client profile";

// Official forge-<coordinate>-installer.jar.sha256 values. Neither the live catalog
// nor a locally replaceable sidecar can authorize a new executable toolchain.
static INSTALLERS: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
    include_str!("forge/installers.sha256")
        .lines()
        .map(|line| line.split_once(' ').unwrap())
        .collect()
});

fn releases(xml: &str) -> Result<Vec<String>, String> {
    let versions = loader_catalog::maven(xml, |version| {
        if !INSTALLERS.contains_key(version) {
            return None;
        }
        let (minor, patch) = version.strip_prefix("1.20.1-47.")?.split_once('.')?;
        Some([
            47,
            loader_catalog::number(minor)?,
            loader_catalog::number(patch)?,
        ])
    })?;
    if versions.is_empty() {
        return Err("No supported releases in Forge metadata".into());
    }
    Ok(versions.into_values().rev().map(str::to_owned).collect())
}

pub fn versions(cache: &Path, game: &str) -> Result<Vec<String>, String> {
    if game != GAME {
        return if manifest::supported_id(game) {
            Ok(Vec::new())
        } else {
            Err(format!("Unsupported Minecraft version: {game}"))
        };
    }
    let path = Path::new(CATALOG);
    if !download::offline()
        && let Ok(xml) = loader_catalog::metadata(METADATA, "Forge")
    {
        let versions = releases(&xml)?;
        cache::write(cache, path, xml.as_bytes()).map_err(|e| e.to_string())?;
        return Ok(versions);
    }
    match cache::read(cache, path, loader_catalog::LIMIT).map_err(|e| e.to_string())? {
        Some(bytes) => releases(std::str::from_utf8(&bytes).map_err(|_| "Invalid Forge metadata")?),
        None => Ok(vec![VERSION.into()]),
    }
}

pub(crate) fn pinned(game: &str, version: &str) -> bool {
    game == GAME && INSTALLERS.contains_key(version)
}

fn selected(row: &Instance) -> Result<Option<&str>, String> {
    let Loader::Forge(version) = &row.loader else {
        return Ok(None);
    };
    if !pinned(&row.version, version) {
        return Err(format!(
            "Unsupported Forge {version} for Minecraft {}",
            row.version
        ));
    }
    Ok(Some(version))
}

pub fn supported(row: &Instance) -> Result<bool, String> {
    Ok(selected(row)?.is_some())
}

fn installer(
    root: &Path,
    version: &str,
    cancel: &AtomicBool,
    progress: &Progress<'_>,
) -> Result<ZipArchive<Cursor<Vec<u8>>>, String> {
    let expected = INSTALLERS.get(version).ok_or(INVALID)?;
    let matches = |bytes: &[u8]| format!("{:x}", Sha256::digest(bytes)) == *expected;
    let job = Job::new(cancel);
    job.check().map_err(|e| e.to_string())?;
    let relative = format!("net/minecraftforge/forge/{version}/forge-{version}-installer.jar");
    let path = Path::new("libraries").join(&relative);
    let mismatch = "Forge installer SHA-256 mismatch";
    let (bytes, transferred) =
        match cache::read(root, &path, MAX_INSTALLER).map_err(|e| e.to_string())? {
            Some(bytes) if matches(&bytes) => (bytes, 0),
            Some(_) if download::offline() => return Err(download::missing(mismatch)),
            None if download::offline() => {
                return Err(download::missing(format!(
                    "Forge {version} installer is not cached"
                )));
            }
            _ => {
                let body = loader_catalog::fetch(&format!("{MAVEN}{relative}"))?;
                let len = body.content_length().unwrap_or_default();
                if len > MAX_INSTALLER {
                    return Err("Forge installer too large".into());
                }
                progress(0, 1, 0, len);
                let mut bytes = Vec::with_capacity(len as usize);
                let size = job
                    .copy(body.into_reader().take(MAX_INSTALLER + 1), &mut bytes)
                    .map_err(|e| e.to_string())?;
                if size > MAX_INSTALLER || !matches(&bytes) {
                    return Err(mismatch.into());
                }
                cache::write(root, &path, &bytes).map_err(|e| e.to_string())?;
                (bytes, size)
            }
        };
    job.check().map_err(|e| e.to_string())?;
    progress(1, 1, transferred, 0);
    ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())
}

pub(crate) fn install(
    row: &Instance,
    cache: &Path,
    java: &Path,
    vanilla: &[Artifact],
    cancel: &AtomicBool,
    progress: &Progress<'_>,
) -> Result<Vec<PathBuf>, String> {
    let version = selected(row)?.ok_or("Expected a Forge instance")?;
    let (client, libraries) = vanilla.split_last().ok_or("Missing Minecraft client")?;
    if client.path != Path::new("versions/1.20.1/1.20.1.jar")
        || client.sha1 != "0c3ec587af28e5a785c0b4a7b8a30f9a8f78f838"
        || client.size != 23_028_853
    {
        return Err("Expected the official Minecraft 1.20.1 client".into());
    }
    let mut installer = installer(cache, version, cancel, progress)?;
    let plan = profile::plan(&mut installer, version)?;
    download::fetch_game(cache, &plan.files, cancel, progress, false)?;
    patch::apply(cache, java, &mut installer, &plan, client, cancel)
        .map_err(|e| format!("Forge {version}: {e}"))?;
    // FML loads the patched client, extra resources, languages and universal JAR
    // from libraryDirectory. Never expose the obfuscated vanilla client to ModLauncher.
    Ok(plan.files[..plan.runtime]
        .iter()
        .chain(libraries)
        .map(|f| cache.join(&f.path))
        .collect())
}
