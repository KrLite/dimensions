use std::{collections::BTreeMap, path::Path};

use crate::download::{self, Artifact};
use serde::{Deserialize, Serialize};
use ureq::{Body, http::Response};

mod cache;
mod meta;

use meta::{Game, Meta, Release};

const META: &str = "https://meta.fabricmc.net/v2/versions/loader";
const MAVEN: &str = "https://maven.fabricmc.net";
const LOADER: &str = "net.fabricmc:fabric-loader";
const INTERMEDIARY: &str = "net.fabricmc:intermediary";
const DEFAULT: &str = "0.20.1";
const EMPTY: &str = "0.0.0";
const INVALID: &str = "Invalid Fabric metadata";
const MAX_PROFILE: u64 = 32 * 1024;
const MAX_VERSIONS: usize = 512;

// Runtime modules in the pinned loader, also the supported client classpath for Meta v2.
const RUNTIME: [(&str, &str, u64, &str); 6] = [
    (
        "org.ow2.asm:asm",
        "9.10.1",
        126_151,
        "ada2141c0cc52ee8f5c48cd5fa4ce0e794f22236",
    ),
    (
        "org.ow2.asm:asm-analysis",
        "9.10.1",
        35_140,
        "8d49f14d51f632cb1d87c88d1ceaf50db0d8af1b",
    ),
    (
        "org.ow2.asm:asm-commons",
        "9.10.1",
        74_840,
        "4229e4c55fd8e01c23f9fe9884075cc628aacc50",
    ),
    (
        "org.ow2.asm:asm-tree",
        "9.10.1",
        51_958,
        "e244332a17564c1d1572449399a842de35881be2",
    ),
    (
        "org.ow2.asm:asm-util",
        "9.10.1",
        95_628,
        "7bb9d450e8d4cbf9f9e04096c44bbfe7fba80b15",
    ),
    (
        "net.fabricmc:sponge-mixin",
        "0.17.5+mixin.0.8.7",
        1_551_593,
        "0cef8519a91129d0c21fa03bb9378f0e8ca810e5",
    ),
];

fn pinned(game: &str) -> bool {
    matches!(game, "1.21.11" | "26.3" | "26.4.1")
}

fn pinned_artifact(module: &str, version: &str) -> Option<(u64, &'static str)> {
    match (module, version) {
        (LOADER, DEFAULT) => Some((1_988_880, "7c7f9831e9f27b303d5d08decb5f4258a9f03296")),
        (INTERMEDIARY, EMPTY) => Some((572, "29daec33f16264c910f74a926406bae5cf36d81e")),
        (INTERMEDIARY, "1.21.11") => Some((797_685, "f1e2033afc8b637150c223b2bfd352d37544bc96")),
        _ => None,
    }
}

fn path(module: &str, version: &str) -> String {
    let (group, name) = module.split_once(':').unwrap();
    format!(
        "{}/{name}/{version}/{name}-{version}.jar",
        group.replace('.', "/")
    )
}

fn jar(module: &str, version: &str, size: u64, sha1: impl Into<String>) -> Artifact {
    let path = path(module, version);
    Artifact {
        path: format!("libraries/{path}").into(),
        url: format!("{MAVEN}/{path}"),
        size,
        sha1: sha1.into(),
    }
}

#[derive(Deserialize, Serialize)]
struct Pin {
    size: u64,
    sha1: String,
}

const JAR_SIZES: std::ops::RangeInclusive<u64> = 1..=32 * 1024 * 1024;

fn valid_sha1(sha1: &str) -> bool {
    sha1.len() == 40 && sha1.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Pin {
    fn known(module: &str, version: &str) -> Option<Self> {
        pinned_artifact(module, version).map(|(size, sha1)| Self {
            size,
            sha1: sha1.into(),
        })
    }

    fn valid(&self, module: &str, version: &str) -> bool {
        JAR_SIZES.contains(&self.size)
            && valid_sha1(&self.sha1)
            && pinned_artifact(module, version)
                .is_none_or(|pin| pin == (self.size, self.sha1.as_str()))
    }

    fn fetch(module: &str, version: &str) -> Result<Self, String> {
        if let Some(pin) = Self::known(module, version) {
            return Ok(pin);
        }
        let url = format!("{MAVEN}/{}", path(module, version));
        let sha1 = get(&format!("{url}.sha1"), 128)?;
        let sha1 = std::str::from_utf8(&sha1).map_err(|_| INVALID)?.trim();
        if !valid_sha1(sha1) {
            return Err(format!("Invalid Fabric SHA-1: {module}:{version}"));
        }
        let response = response(crate::network::metadata_head(&url))?;
        let size = response
            .headers()
            .get("content-length")
            .and_then(|h| h.to_str().ok()?.parse().ok())
            .ok_or(INVALID)?;
        if !JAR_SIZES.contains(&size) {
            return Err(format!("Invalid Fabric size: {module}:{version}"));
        }
        Ok(Self {
            size,
            sha1: sha1.into(),
        })
    }
}

fn classpath<'a>(
    game: Game<'_>,
    loader: &str,
    runtime: impl Iterator<Item = (&'a str, &'a str, u64, &'a str)>,
    client: Pin,
    mappings: Pin,
) -> Vec<Artifact> {
    let mut files = Vec::with_capacity(RUNTIME.len() + 2);
    files.extend(runtime.map(|(name, version, size, sha1)| jar(name, version, size, sha1)));
    files.push(jar(LOADER, loader, client.size, client.sha1));
    // Unobfuscated releases share the empty mappings JAR but keep versioned cache paths.
    files.push(Artifact {
        path: Path::new("libraries").join(path(INTERMEDIARY, game.id)),
        url: format!("{MAVEN}/{}", path(INTERMEDIARY, game.mappings)),
        size: mappings.size,
        sha1: mappings.sha1,
    });
    files
}

pub fn libraries(version: &str) -> Result<Vec<Artifact>, String> {
    if !pinned(version) {
        return Err(format!("Unsupported Minecraft version: {version}"));
    }
    let game = Game::new(version)?;
    Ok(classpath(
        game,
        DEFAULT,
        RUNTIME.into_iter(),
        Pin::known(LOADER, DEFAULT).unwrap(),
        Pin::known(INTERMEDIARY, game.mappings).unwrap(),
    ))
}

fn response(result: Result<Response<Body>, ureq::Error>) -> Result<Response<Body>, String> {
    let response = result.map_err(|e| format!("Could not fetch Fabric metadata: {e}"))?;
    if response.status() != 200 {
        return Err(format!(
            "Fabric request failed (HTTP {})",
            response.status()
        ));
    }
    Ok(response)
}

fn get(url: &str, limit: u64) -> Result<Vec<u8>, String> {
    response(crate::network::metadata_get(url))?
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_vec()
        .map_err(|e| format!("Could not read Fabric metadata: {e}"))
}

#[derive(Deserialize, Serialize)]
struct Profile<'a> {
    game: &'a str,
    #[serde(borrow)]
    meta: Meta<'a>,
    loader: Pin,
    intermediary: Pin,
}

impl Profile<'_> {
    fn files(self, game: Game<'_>, loader: &str) -> Vec<Artifact> {
        classpath(
            game,
            loader,
            self.meta.runtime(),
            self.loader,
            self.intermediary,
        )
    }
}

pub(crate) fn compatible(game: &str, loader: &str) -> bool {
    Game::new(game).is_ok_and(|target| target.release(loader).is_some())
}

pub fn valid_loader(loader: &str) -> bool {
    meta::release(loader).is_some()
}

type Versions = BTreeMap<Release, String>;

pub fn versions(cache: &Path, game: &str) -> Result<Vec<String>, String> {
    let target = Game::new(game)?;
    let mut versions = if download::offline() {
        cache::versions(cache, target)?
    } else {
        let bytes = get(&format!("{META}/{game}"), 4 * 1024 * 1024)?;
        meta::versions(target, &bytes)?
    };
    if pinned(game) {
        versions
            .entry(meta::release(DEFAULT).unwrap())
            .or_insert_with(|| DEFAULT.into());
    }
    Ok(versions.into_values().rev().collect())
}

pub fn resolve(cache: &Path, game: &str, loader: &str) -> Result<Vec<Artifact>, String> {
    if pinned(game) && loader == DEFAULT {
        return libraries(game);
    }
    let target = Game::new(game)?;
    if target.release(loader).is_none() {
        return Err("Unsupported Fabric Loader version".into());
    }
    let file = cache
        .join("fabric")
        .join(game)
        .join(format!("{loader}.json"));
    if let Some(bytes) = cache::read(&file).map_err(|e| e.to_string())?
        && let Some(profile) = cache::profile(&bytes, target, loader)
    {
        return Ok(profile.files(target, loader));
    }
    if download::offline() {
        return Err(download::missing(format!(
            "Fabric {loader} for Minecraft {game} is not cached"
        )));
    }
    let bytes = get(&format!("{META}/{game}/{loader}"), MAX_PROFILE)?;
    let meta = Meta::parse(&bytes, target, loader)?;
    let profile = Profile {
        game,
        meta,
        loader: Pin::fetch(LOADER, loader)?,
        intermediary: Pin::fetch(INTERMEDIARY, target.mappings)?,
    };
    crate::operation::checkpoint()?;
    cache::store(&file, &profile).map_err(|e| e.to_string())?;
    Ok(profile.files(target, loader))
}

#[cfg(test)]
mod profiles;
#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[cfg(unix)]
    #[test]
    fn shared_profile_file_is_not_treated_as_repairable_content() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let path = dir.path().join("fabric/1.21.11/0.20.1.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::hard_link(outside.path(), path).unwrap();
        let error = download::cache_only(true, || versions(dir.path(), "1.21.11")).unwrap_err();
        assert!(error.contains("shared"), "{error}");
    }

    #[test]
    fn loader_classpath_includes_obfuscated_client_mappings() {
        let files = libraries("1.21.11").unwrap();
        let names: Vec<_> = files
            .iter()
            .map(|file| file.path.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "asm-9.10.1.jar",
                "asm-analysis-9.10.1.jar",
                "asm-commons-9.10.1.jar",
                "asm-tree-9.10.1.jar",
                "asm-util-9.10.1.jar",
                "sponge-mixin-0.17.5+mixin.0.8.7.jar",
                "fabric-loader-0.20.1.jar",
                "intermediary-1.21.11.jar",
            ]
        );
        for file in &files {
            let path = file.path.strip_prefix("libraries").unwrap();
            assert_eq!(
                file.url,
                format!("https://maven.fabricmc.net/{}", path.display())
            );
        }
        let mappings = files.last().unwrap();
        assert_eq!(mappings.size, 797_685);
        assert_eq!(mappings.sha1, "f1e2033afc8b637150c223b2bfd352d37544bc96");
    }

    #[test]
    fn unobfuscated_clients_use_shared_source_and_separate_cache_paths() {
        for version in ["26.3", "26.4.1"] {
            let files = libraries(version).unwrap();
            let mappings = files.last().unwrap();
            assert_eq!(
                mappings.url,
                "https://maven.fabricmc.net/net/fabricmc/intermediary/0.0.0/intermediary-0.0.0.jar"
            );
            assert_eq!(
                mappings.path,
                Path::new(&format!(
                    "libraries/net/fabricmc/intermediary/{version}/intermediary-{version}.jar"
                ))
            );
            assert_eq!(mappings.size, 572);
            assert_eq!(mappings.sha1, "29daec33f16264c910f74a926406bae5cf36d81e");
        }
    }

    #[test]
    fn unknown_releases_do_not_fall_back_to_empty_mappings() {
        assert!(libraries("1.21.10").is_err());
        assert!(libraries("26.4").is_err());
    }
}
