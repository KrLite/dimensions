use std::{collections::BTreeMap, path::Path};

use serde::{Deserialize, Serialize, de::DeserializeOwned};

use crate::{
    download::{self, Artifact},
    loader_catalog, manifest,
};

mod profile;
use profile::Profile;

pub const VERSION: &str = "0.30.2";
pub(crate) const MAIN: &str = "org.quiltmc.loader.impl.launch.knot.KnotClient";

const FABRIC: &str = "https://maven.fabricmc.net";
const QUILT: &str = "https://maven.quiltmc.org/repository/release";
const META: &str = "https://meta.quiltmc.org/v3/versions/loader";
const INVALID: &str = "Invalid Quilt metadata";
const LIMIT: u64 = 256 * 1024;

fn number(part: &str) -> Option<u32> {
    if part.len() > 1 && part.starts_with('0') {
        return None;
    }
    loader_catalog::number(part)
}

fn release(loader: &str) -> Option<[u32; 3]> {
    let (major, rest) = loader.split_once('.')?;
    let (minor, patch) = rest.split_once('.')?;
    let version = [number(major)?, number(minor)?, number(patch)?];
    // 0.23 introduced the v2 launcher metadata used by modern clients.
    (version >= [0, 23, 0]).then_some(version)
}

pub fn valid_loader(loader: &str) -> bool {
    release(loader).is_some()
}

pub(crate) fn compatible(java: u32, loader: &str) -> bool {
    // Meta also lists older loaders that cannot run without mappings.
    release(loader).is_some_and(|v| java < 25 || v >= [0, 30, 0])
}

fn cached<T: DeserializeOwned>(cache: &Path, path: &str, game: &str) -> Result<Option<T>, String> {
    let Some(bytes) =
        manifest::cache::read(cache, Path::new(path), LIMIT).map_err(|e| e.to_string())?
    else {
        return Ok(None);
    };
    let Ok((id, value)) = serde_json::from_slice::<(&str, T)>(&bytes) else {
        return Ok(None);
    };
    Ok((id == game).then_some(value))
}

fn store(cache: &Path, path: &str, game: &str, value: &impl Serialize) -> Result<(), String> {
    let bytes = serde_json::to_vec(&(game, value)).map_err(|e| e.to_string())?;
    manifest::cache::write(cache, Path::new(path), &bytes).map_err(|e| e.to_string())
}

fn catalog(game: &str) -> Result<Vec<String>, String> {
    // The shared loader catalog only accepts its original set of game IDs.
    if matches!(game, "1.21.11" | "26.3" | "26.4.1") {
        return loader_catalog::versions(game, "quilt");
    }
    #[derive(Deserialize)]
    struct Entry<'a> {
        #[serde(borrow)]
        loader: Loader<'a>,
    }
    #[derive(Deserialize)]
    struct Loader<'a> {
        version: &'a str,
        maven: &'a str,
    }
    let body = loader_catalog::metadata(&format!("{META}/{game}"), "Quilt")?;
    let entries: Vec<Entry<'_>> = serde_json::from_str(&body).map_err(|_| INVALID)?;
    let mut versions = BTreeMap::new();
    for Entry { loader } in entries {
        if loader.maven.rsplit_once(':') == Some(("org.quiltmc:quilt-loader", loader.version))
            && let Some(key) = release(loader.version)
        {
            versions.insert(key, loader.version);
        }
    }
    Ok(versions.into_values().rev().map(str::to_owned).collect())
}

pub fn versions(cache: &Path, game: &str) -> Result<Vec<String>, String> {
    let java = manifest::java_major(game).ok_or("Unsupported Minecraft version")?;
    let path = format!("versions/quilt/{game}.json");
    // Inspect the managed destination before requesting a replacement. Invalid
    // JSON is repairable content; path, permission and sharing errors are not.
    let cached = cached::<Vec<String>>(cache, &path, game)?;
    let error = if download::offline() {
        format!("Quilt versions for Minecraft {game} are not cached")
    } else {
        match catalog(game) {
            Ok(mut versions) => {
                versions.retain(|v| compatible(java, v));
                crate::operation::checkpoint()?;
                store(cache, &path, game, &versions)?;
                return Ok(versions);
            }
            Err(error) => {
                crate::operation::checkpoint()?;
                error
            }
        }
    };
    if let Some(versions) = cached
        && versions.iter().all(|v| compatible(java, v))
    {
        return Ok(versions);
    }
    if game.starts_with("26.") {
        return Ok(vec![VERSION.into()]);
    }
    Err(error)
}

pub fn resolve(cache: &Path, game: &str, loader: &str) -> Result<Vec<Artifact>, String> {
    let java = manifest::java_major(game).ok_or("Unsupported Minecraft version")?;
    if !compatible(java, loader) {
        return Err(format!("Unsupported Quilt {loader} for Minecraft {game}"));
    }
    if loader == VERSION && game.starts_with("26.") {
        return Ok(libraries());
    }
    let path = format!("versions/quilt/{game}/{loader}.json");
    if let Some(mut profile) = cached::<Profile>(cache, &path, game)?
        && let Ok(files) = profile.artifacts(game, loader, false)
    {
        return Ok(files);
    }
    if download::offline() {
        return Err(download::missing(format!(
            "Quilt {loader} for Minecraft {game} is not cached"
        )));
    }
    // The selected loader endpoint includes checksums and works even when
    // Quilt has not published a launcher /profile/json for the game yet.
    let mut profile: Profile = get(&format!("{META}/{game}/{loader}"))?
        .with_config()
        .limit(LIMIT)
        .read_json()
        .map_err(|_| INVALID)?;
    let files = profile.artifacts(game, loader, true)?;
    crate::operation::checkpoint()?;
    store(cache, &path, game, &profile)?;
    Ok(files)
}

fn get(url: &str) -> Result<ureq::Body, String> {
    let response =
        crate::network::metadata_get(url).map_err(|e| format!("Could not fetch {url}: {e}"))?;
    if response.status() != 200 {
        return Err(format!(
            "Could not fetch {url} (HTTP {})",
            response.status()
        ));
    }
    Ok(response.into_body())
}

fn jar(maven: &str, path: &str, size: u64, sha1: &str) -> Artifact {
    Artifact {
        path: format!("libraries/{path}").into(),
        url: format!("{maven}/{path}"),
        size,
        sha1: sha1.into(),
    }
}

const PINNED: &[(&str, &str, u64, &str)] = &[
    (
        FABRIC,
        "net/fabricmc/sponge-mixin/0.17.4+mixin.0.8.7/sponge-mixin-0.17.4+mixin.0.8.7.jar",
        1_539_080,
        "5f66cc9f59b8efaa942155a3d5a30599bf6640dd",
    ),
    (
        QUILT,
        "org/quiltmc/quilt-json5/1.0.4+final/quilt-json5-1.0.4+final.jar",
        25_897,
        "c7705a5fca3d4e85a8c8a1fc0c6c5758c0a0325c",
    ),
    (
        FABRIC,
        "org/ow2/asm/asm/9.10.1/asm-9.10.1.jar",
        126_151,
        "ada2141c0cc52ee8f5c48cd5fa4ce0e794f22236",
    ),
    (
        FABRIC,
        "org/ow2/asm/asm-analysis/9.10.1/asm-analysis-9.10.1.jar",
        35_140,
        "8d49f14d51f632cb1d87c88d1ceaf50db0d8af1b",
    ),
    (
        FABRIC,
        "org/ow2/asm/asm-commons/9.10.1/asm-commons-9.10.1.jar",
        74_840,
        "4229e4c55fd8e01c23f9fe9884075cc628aacc50",
    ),
    (
        FABRIC,
        "org/ow2/asm/asm-tree/9.10.1/asm-tree-9.10.1.jar",
        51_958,
        "e244332a17564c1d1572449399a842de35881be2",
    ),
    (
        FABRIC,
        "org/ow2/asm/asm-util/9.10.1/asm-util-9.10.1.jar",
        95_628,
        "7bb9d450e8d4cbf9f9e04096c44bbfe7fba80b15",
    ),
    (
        QUILT,
        "org/quiltmc/quilt-config/1.3.3/quilt-config-1.3.3.jar",
        155_315,
        "0545505bf3582359ec2bcafb14435a0621bca583",
    ),
    (
        QUILT,
        "org/quiltmc/quilt-loader/0.30.2/quilt-loader-0.30.2.jar",
        3_159_782,
        "6d9a96b5d366ea2d7c008a182c5148080dadfacb",
    ),
];

pub(crate) fn libraries() -> Vec<Artifact> {
    // Quilt selects empty mappings internally for unobfuscated Minecraft 26.x.
    PINNED
        .iter()
        .map(|&(maven, path, size, sha1)| jar(maven, path, size, sha1))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_numbers_and_unobfuscated_cutoff() {
        assert!(valid_loader("0.29.2"));
        assert!(!valid_loader("0.22.0"));
        let compatible =
            |game, loader| super::compatible(manifest::java_major(game).unwrap(), loader);
        assert!(compatible("25w46a", "0.29.2"));
        assert!(!compatible("26.1-snapshot-1", "0.29.2"));
        assert!(compatible("1.21.11", "0.29.2"));
        assert!(!compatible("26.3", "0.29.2"));
        assert!(compatible("26.4.1", "0.30.0"));
        assert!(compatible("26.4.1", "1.0.0"));
        for bad in [
            "0.30",
            "0.30.1-beta.1",
            "0.30.01",
            "0.30.+1",
            "0.30.1/other",
            "0..1",
            "0.30.4294967296",
        ] {
            assert!(!valid_loader(bad), "{bad}");
        }
    }

    #[test]
    fn offline_catalog_and_profiles_are_scoped_to_the_selection() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path();
        download::cache_only(true, || {
            assert!(versions(cache, "26.3/../other").is_err());
            assert_eq!(versions(cache, "26.3").unwrap(), [VERSION]);
            assert_eq!(
                resolve(cache, "26.3", VERSION)
                    .unwrap()
                    .last()
                    .unwrap()
                    .sha1,
                "6d9a96b5d366ea2d7c008a182c5148080dadfacb"
            );
            assert!(resolve(cache, "26.3", "0.30.1").is_err());
            let releases = ["0.30.2", "0.30.1"];
            store(cache, "versions/quilt/26.3.json", "26.3", &releases).unwrap();
            assert_eq!(versions(cache, "26.3").unwrap(), releases);
            assert!(versions(cache, "1.21.11").is_err());
        });
    }

    #[cfg(unix)]
    #[test]
    fn shared_catalog_file_is_not_treated_as_repairable_content() {
        let dir = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let path = dir.path().join("versions/quilt/26.3.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::hard_link(outside.path(), &path).unwrap();
        let error = download::cache_only(true, || versions(dir.path(), "26.3")).unwrap_err();
        assert!(error.contains("link"), "{error}");
    }

    #[test]
    fn unobfuscated_client_uses_only_runtime_jars() {
        let files = libraries();
        let names: Vec<_> = files
            .iter()
            .map(|file| file.path.file_name().unwrap().to_str().unwrap())
            .collect();
        assert_eq!(
            names,
            [
                "sponge-mixin-0.17.4+mixin.0.8.7.jar",
                "quilt-json5-1.0.4+final.jar",
                "asm-9.10.1.jar",
                "asm-analysis-9.10.1.jar",
                "asm-commons-9.10.1.jar",
                "asm-tree-9.10.1.jar",
                "asm-util-9.10.1.jar",
                "quilt-config-1.3.3.jar",
                &format!("quilt-loader-{VERSION}.jar"),
            ]
        );
    }

    #[test]
    fn cache_paths_match_official_maven_sources() {
        for file in libraries() {
            let path = file.path.strip_prefix("libraries").unwrap();
            let maven = if path.starts_with("org/quiltmc") {
                QUILT
            } else {
                FABRIC
            };
            let relative = path.to_str().unwrap().replace('\\', "/");
            assert_eq!(file.url, format!("{maven}/{relative}"));
        }
    }
}
