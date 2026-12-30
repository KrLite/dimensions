use super::{Artifact, Download, META, Platform, cache, valid_hash, validated};
use crate::{download, network};
use serde::Deserialize;
use sha1::{Digest, Sha1};
use std::{
    collections::HashSet,
    io::ErrorKind,
    path::{Path, PathBuf},
};
use ureq::{Body, http::Response};

pub(super) const MANIFEST: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
pub(super) const CATALOG: &str = "versions/version_manifest_v2.json";
const CATALOG_LIMIT: u64 = 4 * 1024 * 1024;
pub(super) const VERSION_LIMIT: u64 = 1024 * 1024;

#[derive(Debug)]
pub struct GameVersion {
    pub id: String,
    pub kind: String,
    pub supported: bool,
}

#[derive(Debug)]
pub struct Release {
    pub major: u32,
    pub index: String,
    pub kind: String,
    pub artifact: Artifact,
}

struct Bundled {
    id: &'static str,
    sha1: &'static str,
    size: u64,
    index: &'static str,
}

const BUNDLED: [Bundled; 3] = [
    Bundled {
        id: "26.4.1",
        sha1: "2e78ccd27d8b41f8450ba452a9d47689ee544578",
        size: 47_944,
        index: "36",
    },
    Bundled {
        id: "26.3",
        sha1: "8a56e718e635b6285e362744be29149f3402cc6c",
        size: 45_476,
        index: "34",
    },
    Bundled {
        id: "1.21.11",
        sha1: "4d5135cf09ae5cffc9af649d7a5ab24934ebca7b",
        size: 42_248,
        index: "29",
    },
];

// Also allow verified imports before the first catalog refresh. Keep the three
// default choices above separate: the app uses them to detect an empty catalog.
const IMPORT_PINS: [Bundled; 2] = [
    Bundled {
        id: "1.20.1",
        sha1: "7d22ec1fc932b4fcd0606ad7d076e47c31bb98c9",
        size: 35_038,
        index: "5",
    },
    Bundled {
        id: "1.16.5",
        sha1: "fba9f7833e858a1257d810d21a3a9e3c967f9077",
        size: 29_287,
        index: "1.16",
    },
];

fn positive(number: &str) -> Option<u32> {
    if !matches!(number.as_bytes(), [b'1'..=b'9', ..]) {
        return None;
    }
    number.parse().ok()
}

// The v2 catalog has no Java field. Infer eligibility from Mojang's naming eras,
// then check the actual runtime and component in the pinned version JSON.
pub(super) fn target(id: &str) -> Option<(u32, &'static str)> {
    if id.len() > 64 {
        return None;
    }
    if let Some((year, rest)) = id.split_once('w') {
        let (week, build) = rest.split_at_checked(2)?;
        if year.len() != 2
            || !week.bytes().all(|b| b.is_ascii_digit())
            || !(matches!(build.as_bytes(), [b'a'..=b'z']) || id == "25w14craftmine")
        {
            return None;
        }
        let year = positive(year)?;
        let week = week.parse::<u32>().ok()?;
        if !(1..=53).contains(&week) || (year, week) < (24, 14) {
            return None;
        }
        return Some((if year < 26 { 21 } else { 25 }, "snapshot"));
    }
    let (base, suffix) = id
        .split_once('-')
        .map_or((id, None), |(base, suffix)| (base, Some(suffix)));
    let mut parts = base.split('.');
    let first = positive(parts.next()?)?;
    let second = positive(parts.next()?)?;
    let patch = match parts.next() {
        Some(value) => positive(value)?,
        None => 0,
    };
    if parts.next().is_some() {
        return None;
    }
    let major = match (first, second, patch) {
        // Only the releases using LWJGL 3 and the modern argument format.
        // 1.17 uses Java 16. Older snapshots can cross Java/native boundaries.
        (1, 13 | 15, 0..=2) | (1, 14, 0..=4) | (1, 16, 0..=5) if suffix.is_none() => 8,
        (1, 18, 0..=2) | (1, 19 | 20, 0..=4) if suffix.is_none() => 17,
        (1, _, _) if (second, patch) >= (20, 5) => 21,
        (26..=99, _, _) => 25,
        _ => return None,
    };
    let Some(suffix) = suffix else {
        return Some((major, "release"));
    };
    let build = if major == 21 {
        suffix
            .strip_prefix("pre")
            .or_else(|| suffix.strip_prefix("rc"))?
    } else {
        let (stage, build) = suffix.split_once('-')?;
        if !matches!(stage, "snapshot" | "pre" | "rc") {
            return None;
        }
        build
    };
    positive(build)?;
    Some((major, "snapshot"))
}

pub(super) fn legacy_natives(id: &str, major: u32) -> bool {
    major == 8 || (major == 17 && id.starts_with("1.18"))
}

fn available(id: &str, os: &str, arch: &str) -> Option<(u32, &'static str)> {
    let (major, kind) = target(id)?;
    crate::jre::runtime(major, os, arch)?;
    // The 1.18 JRE also exists for ARM, but the client's LWJGL 3.2 jars do not.
    (!legacy_natives(id, major) || arch == "x86_64").then_some((major, kind))
}

pub fn supported_id(id: &str) -> bool {
    available(id, std::env::consts::OS, std::env::consts::ARCH).is_some()
}

pub fn java_major(id: &str) -> Option<u32> {
    target(id).map(|(major, _)| major)
}

#[derive(Deserialize)]
struct Catalog<'a> {
    #[serde(borrow)]
    versions: Vec<Entry<'a>>,
}

#[derive(Deserialize)]
struct Entry<'a> {
    id: &'a str,
    #[serde(rename = "type")]
    kind: &'a str,
    url: &'a str,
    sha1: &'a str,
}

fn entries(bytes: &[u8]) -> Result<Vec<Entry<'_>>, CatalogFailure> {
    let Catalog { versions } = serde_json::from_slice(bytes)
        .map_err(|e| CatalogFailure::content(format!("Invalid Minecraft version catalog: {e}")))?;
    if versions.is_empty() {
        return Err(CatalogFailure::content(
            "Empty Minecraft version catalog".into(),
        ));
    }
    let mut ids = HashSet::with_capacity(versions.len());
    for entry in &versions {
        let id = entry.id;
        // Historic names contain spaces. They are display-only, never cache paths.
        let filename = entry
            .url
            .strip_prefix(META)
            .and_then(|path| path.strip_prefix('/'))
            .and_then(|path| path.strip_prefix(entry.sha1))
            .and_then(|path| path.strip_prefix('/'))
            .and_then(|path| path.strip_suffix(".json"));
        if id.is_empty()
            || id.len() > 64
            || !ids.insert(id)
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b".-_ ".contains(&b))
            || id.contains("..")
            || id.ends_with(['.', ' '])
            || id.starts_with(' ')
            || !matches!(
                entry.kind,
                "release" | "snapshot" | "old_alpha" | "old_beta"
            )
            || target(id).is_some_and(|(_, kind)| kind != entry.kind)
            || !valid_hash(entry.sha1)
            || !filename.is_some_and(|name| {
                name == id || (id.contains(' ') && name == id.replace(' ', "%20"))
            })
        {
            return Err(CatalogFailure::terminal(
                "Invalid Minecraft version catalog entry".into(),
            ));
        }
    }
    Ok(versions)
}

fn metadata_request() -> impl Fn(&str) -> Result<Response<Body>, ureq::Error> {
    network::metadata_get
}

fn read_metadata(
    response: Result<Response<Body>, ureq::Error>,
    limit: u64,
) -> Result<Vec<u8>, String> {
    let mut response = response.map_err(|e| format!("Could not fetch Minecraft metadata: {e}"))?;
    if response.status() != 200 {
        return Err(format!(
            "Minecraft metadata request failed (HTTP {})",
            response.status()
        ));
    }
    response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| format!("Could not read Minecraft metadata: {e}"))
}

pub(super) fn fetch_version(
    id: &str,
    url: &str,
    sha1: &str,
    mirror: bool,
    request: &download::Request<'_>,
) -> Result<Vec<u8>, String> {
    let verified = |response| {
        let bytes = read_metadata(response, VERSION_LIMIT)?;
        if !format!("{:x}", Sha1::digest(&bytes)).eq_ignore_ascii_case(sha1) {
            return Err(format!("Minecraft {id} metadata SHA-1 mismatch"));
        }
        Ok(bytes)
    };
    if mirror
        && let Some(response) = download::mirror_package(url, request)?
        && let Ok(bytes) = verified(Ok(response))
    {
        return Ok(bytes);
    }
    crate::operation::checkpoint()?;
    verified(request(url))
}

struct CatalogFailure {
    message: String,
    repairable: bool,
}

impl CatalogFailure {
    fn content(message: String) -> Self {
        Self {
            message,
            repairable: true,
        }
    }

    fn terminal(message: String) -> Self {
        Self {
            message,
            repairable: false,
        }
    }
}

fn with_catalog<T>(
    cache: &Path,
    refresh: bool,
    select: impl FnOnce(&[Entry<'_>]) -> T,
) -> Result<Option<T>, CatalogFailure> {
    let path = Path::new(CATALOG);
    let fetch = refresh && !download::offline();
    // Inspect the managed destination before requesting a replacement. Invalid
    // catalog content is repairable; path, permission and sharing errors are not.
    let local = match cache::read(cache, path, CATALOG_LIMIT) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::InvalidData => {
            if !fetch {
                return Err(CatalogFailure::content(error.to_string()));
            }
            None
        }
        Err(error) => return Err(CatalogFailure::terminal(error.to_string())),
    };
    let bytes = if fetch {
        // This is the trust root for version hashes, not a pinned package.
        let request = metadata_request();
        crate::operation::checkpoint().map_err(CatalogFailure::terminal)?;
        read_metadata(request(MANIFEST), CATALOG_LIMIT).map_err(CatalogFailure::terminal)?
    } else if let Some(bytes) = local {
        bytes
    } else {
        return Ok(None);
    };
    let rows = entries(&bytes).map_err(|failure| {
        if fetch {
            CatalogFailure::terminal(failure.message)
        } else {
            failure
        }
    })?;
    if fetch {
        crate::operation::checkpoint().map_err(CatalogFailure::terminal)?;
        cache::write(cache, path, &bytes)
            .map_err(|error| CatalogFailure::terminal(error.to_string()))?;
    }
    Ok(Some(select(&rows)))
}

pub fn catalog(cache: &Path, refresh: bool) -> Result<Vec<GameVersion>, String> {
    let rows = match with_catalog(cache, refresh, |entries| {
        entries
            .iter()
            .map(|row| GameVersion {
                id: row.id.into(),
                kind: row.kind.into(),
                supported: supported_id(row.id),
            })
            .collect()
    }) {
        Ok(rows) => rows,
        Err(failure) if failure.repairable => None,
        Err(failure) => return Err(failure.message),
    };
    Ok(rows.unwrap_or_else(|| {
        BUNDLED
            .iter()
            .map(|row| GameVersion {
                id: row.id.into(),
                kind: "release".into(),
                supported: supported_id(row.id),
            })
            .collect()
    }))
}

fn checksum(cache: &Path, id: &str, bundled: Option<&Bundled>) -> Result<String, String> {
    let lookup = |entries: &[Entry<'_>]| {
        entries
            .iter()
            .find(|row| row.id == id)
            .map(|row| row.sha1.to_owned())
    };
    match with_catalog(cache, false, |entries| lookup(entries)) {
        Ok(Some(Some(sha1))) => return Ok(sha1),
        Ok(_) => {
            if let Some(row) = bundled {
                return Ok(row.sha1.into());
            }
        }
        Err(failure) if failure.repairable => {
            if download::offline() {
                return bundled
                    .map(|row| row.sha1.into())
                    .ok_or_else(|| download::missing(failure.message));
            }
        }
        Err(failure) => return Err(failure.message),
    }
    if download::offline() {
        return Err(download::missing(format!(
            "Minecraft {id} is not in the offline version catalog"
        )));
    }
    with_catalog(cache, true, |entries| lookup(entries))
        .map_err(|failure| failure.message)?
        .flatten()
        .ok_or_else(|| format!("Unknown Minecraft version: {id}"))
}

pub fn resolve(cache: &Path, id: &str) -> Result<Release, String> {
    metadata(cache, id, None, None, false).map(|(release, _)| release)
}

pub(crate) fn resolve_for_launch(cache: &Path, id: &str, mirror: bool) -> Result<Release, String> {
    metadata(cache, id, None, Some(mirror), false).map(|(release, _)| release)
}

pub(crate) fn resolve_from(cache: &Path, id: &str, launcher: &Path) -> Result<Release, String> {
    metadata(cache, id, Some(launcher), None, false).map(|(release, _)| release)
}

pub(crate) fn cached_client(cache: &Path, id: &str) -> Result<Option<Artifact>, String> {
    // A missing client pin allows legacy JAR extraction; a damaged pin must not.
    let (_, client) = download::cache_only(true, || metadata(cache, id, None, None, true))?;
    Ok(client.map(|file| file.artifact(format!("versions/{id}/{id}.jar").into())))
}

fn metadata(
    cache: &Path,
    id: &str,
    launcher: Option<&Path>,
    mirror: Option<bool>,
    verify_client: bool,
) -> Result<(Release, Option<Download>), String> {
    let (major, kind) = available(id, std::env::consts::OS, std::env::consts::ARCH)
        .ok_or_else(|| format!("Unsupported Minecraft version: {id}"))?;
    let path = PathBuf::from(format!("versions/{id}/{id}.json"));
    let bundled = BUNDLED.iter().chain(&IMPORT_PINS).find(|row| row.id == id);
    let local = match cache::read(cache, &path, VERSION_LIMIT) {
        Ok(bytes) => bytes,
        Err(error)
            if error.kind() == ErrorKind::InvalidData
                && !verify_client
                && (bundled.is_some() || !download::offline()) =>
        {
            None
        }
        Err(error) => return Err(error.to_string()),
    };
    let digest = |bytes: &[u8]| format!("{:x}", Sha1::digest(bytes));
    let local_sha1 = local.as_deref().map(digest);
    // An installed pre-catalog version remains verifiable offline even after
    // Mojang republishes the same ID with new metadata.
    let sha1 = if download::offline()
        && let Some(row) = bundled
        && local_sha1.as_deref() == Some(row.sha1)
    {
        row.sha1.into()
    } else {
        checksum(cache, id, bundled)?
    };
    let url = format!("{META}/{sha1}/{id}.json");
    let (index, size, client) = if let Some(row) = bundled.filter(|row| row.sha1 == sha1)
        && (launcher.is_some()
            || (download::offline()
                && (local.is_none()
                    || (!verify_client && local_sha1.as_deref() != Some(row.sha1)))))
    {
        // Imports can still use the bundled index as an asset hint, and old
        // installations may only have a client JAR for the panorama reader.
        (row.index.into(), row.size, None)
    } else {
        let mut bytes = local.filter(|_| {
            local_sha1
                .as_deref()
                .is_some_and(|hash| hash.eq_ignore_ascii_case(&sha1))
        });
        if bytes.is_none()
            && let Some(launcher) = launcher
        {
            crate::operation::checkpoint()?;
            if let Some(external) =
                cache::read(launcher, &path, VERSION_LIMIT).map_err(|e| e.to_string())?
            {
                if !digest(&external).eq_ignore_ascii_case(&sha1) {
                    return Err(format!(
                        "Minecraft {id} metadata SHA-1 mismatch in launcher cache"
                    ));
                }
                bytes = Some(external);
            }
        }
        let fetched = bytes.is_none();
        let bytes = if let Some(bytes) = bytes {
            bytes
        } else {
            if download::offline() {
                return Err(download::missing(format!(
                    "Minecraft {id} metadata missing or SHA-1 mismatch offline"
                )));
            }
            let mirror = match mirror {
                Some(enabled) => enabled,
                None => network::mirror(cache.parent().ok_or("Invalid runtime directory")?)?,
            };
            fetch_version(id, &url, &sha1, mirror, &metadata_request())?
        };
        let version = validated(id, &bytes, &Platform::host()?)?;
        if fetched {
            crate::operation::checkpoint()?;
            cache::write(cache, &path, &bytes).map_err(|e| e.to_string())?;
        }
        (
            version.asset_index.id.unwrap(),
            bytes.len() as u64,
            Some(version.downloads.client),
        )
    };
    let artifact = Artifact {
        path,
        url,
        size,
        sha1,
    };
    Ok((
        Release {
            major,
            index,
            kind: kind.into(),
            artifact,
        },
        client,
    ))
}

#[cfg(test)]
#[test]
fn legacy_eligibility_requires_both_java_and_client_natives() {
    for os in ["linux", "macos", "windows"] {
        for id in ["1.13", "1.14.4", "1.15.2", "1.16.5", "1.18.2"] {
            assert!(available(id, os, "x86_64").is_some(), "{id}/{os}");
            assert!(available(id, os, "aarch64").is_none(), "{id}/{os}");
        }
        for id in ["1.19", "1.20.1", "1.20.4"] {
            assert!(available(id, os, "x86_64").is_some(), "{id}/{os}");
            assert_eq!(available(id, os, "aarch64").is_some(), os != "linux");
            assert!(available(id, os, "x86").is_none());
        }
    }
}
