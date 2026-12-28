use crate::{
    download::{self, Artifact, Progress},
    library::{Instance, Loader},
    loader_catalog::{self, neo_prefix},
    manifest, neo_patch,
};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

mod cache;
mod profile;

pub const VERSION: &str = "26.3.0.119";
const INSTALLER_SHA256: &str = "59c2e0cc29382afba2935f8314e42d5f4ce8b22b361a7ed27a15cedcd21a7309";
const MAVEN: &str = "https://maven.neoforged.net/releases/";
const CATALOG: &str = "libraries/net/neoforged/neoforge/maven-metadata.xml";

// 26.4.1 currently ships only beta builds, with the same client profile as 26.3.
fn build(prefix: &str, version: &str) -> Option<[u32; 3]> {
    let suffix = version.strip_prefix(prefix)?;
    let number = suffix.strip_suffix("-beta").unwrap_or(suffix);
    if number.len() > 1 && number.starts_with('0') {
        return None;
    }
    let stable = number == suffix;
    let build = loader_catalog::number(number)?;
    // 26.2 switched to NeoForm 2 at 26.2.0.28-beta, before any stable builds.
    if prefix == "26.2.0." && (stable || build >= 28) {
        return None;
    }
    Some([u32::from(stable), 0, build])
}

fn releases(prefix: &str, xml: &str) -> Result<Vec<String>, String> {
    let mut list = loader_catalog::maven(xml, |v| build(prefix, v))?;
    if let Some(key) = build(prefix, VERSION) {
        list.insert(key, VERSION);
    }
    Ok(list.into_values().rev().map(str::to_owned).collect())
}

pub fn versions(cache: &Path, game: &str) -> Result<Vec<String>, String> {
    if !manifest::supported_id(game) {
        return Err(format!("Unsupported Minecraft version: {game}"));
    }
    let Some(prefix) = neo_prefix(game) else {
        return Ok(Vec::new());
    };
    let path = Path::new(CATALOG);
    let error = if download::offline() {
        format!("NeoForge versions for Minecraft {game} are not cached")
    } else {
        match loader_catalog::metadata(loader_catalog::NEOFORGE, "NeoForge") {
            Ok(xml) => {
                let versions = releases(prefix, &xml)?;
                manifest::cache::write(cache, path, xml.as_bytes()).map_err(|e| e.to_string())?;
                return Ok(versions);
            }
            Err(error) => error,
        }
    };
    if let Some(bytes) =
        manifest::cache::read(cache, path, loader_catalog::LIMIT).map_err(|e| e.to_string())?
        && let Ok(xml) = std::str::from_utf8(&bytes)
        && let Ok(versions) = releases(prefix, xml)
    {
        return Ok(versions);
    }
    if build(prefix, VERSION).is_some() {
        return Ok(vec![VERSION.into()]);
    }
    Err(error)
}

pub(crate) fn valid_version(game: &str, version: &str) -> bool {
    neo_prefix(game)
        .and_then(|prefix| build(prefix, version))
        .is_some()
}

fn selected(row: &Instance) -> Result<Option<&str>, String> {
    let Loader::NeoForge(version) = &row.loader else {
        return Ok(None);
    };
    if !valid_version(&row.version, version) {
        return Err(format!(
            "Unsupported NeoForge {version} for Minecraft {}",
            row.version
        ));
    }
    Ok(Some(version))
}

pub fn supported(row: &Instance) -> Result<bool, String> {
    Ok(selected(row)?.is_some())
}

// Ignore the version when resolving overrides, but keep native and API classifiers distinct.
fn module(file: &Artifact) -> Option<(&Path, &str)> {
    let version = file.path.parent()?;
    let module = version.parent()?;
    let classifier = file
        .path
        .file_stem()?
        .to_str()?
        .strip_prefix(module.file_name()?.to_str()?)?
        .strip_prefix('-')?
        .strip_prefix(version.file_name()?.to_str()?)?;
    Some((module, classifier))
}

fn classpath(cache: &Path, overlay: &[Artifact], vanilla: &[Artifact]) -> Vec<PathBuf> {
    let overrides: HashSet<_> = overlay.iter().filter_map(module).collect();
    overlay
        .iter()
        .chain(
            vanilla
                .iter()
                .filter(|f| module(f).is_none_or(|key| !overrides.contains(&key))),
        )
        .map(|f| cache.join(&f.path))
        .collect()
}

pub(crate) fn install(
    row: &Instance,
    cache: &Path,
    java: &Path,
    vanilla: &[Artifact],
    cancel: &AtomicBool,
    progress: &Progress<'_>,
) -> Result<Vec<PathBuf>, String> {
    let version = selected(row)?.ok_or("Expected a NeoForge instance")?;
    let client = vanilla.last().ok_or("Missing Minecraft client")?;
    let mut installer = cache::installer(cache, version, cancel, progress)?;
    let (mut files, universal, tool) = profile::plan(&mut installer, &row.version, version)?;
    // FML locates universal and the patched client under libraryDirectory, not on the classpath.
    let runtime = files.len();
    let tool_path = cache.join(&tool.path);
    files.extend([universal, tool]);
    download::fetch_game(cache, &files, cancel, progress, false)?;
    neo_patch::patch(
        version,
        cache,
        java,
        &mut installer,
        &tool_path,
        &cache.join(&client.path),
        cancel,
    )?;
    Ok(classpath(cache, &files[..runtime], vanilla))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_catalog_keeps_pin_and_selects_exact_game_builds() {
        let root = tempfile::tempdir().unwrap();
        let cache = root.path();
        download::cache_only(true, || {
            assert_eq!(versions(cache, "26.3").unwrap(), [VERSION]);
            assert!(versions(cache, "26.4.1").is_err());
            assert!(versions(cache, "1.21.11").unwrap().is_empty());
            manifest::cache::write(cache, Path::new(CATALOG), b"<versions>
                <version>26.1.2.130</version><version>26.1.0.1-beta</version>
                <version>26.2.0.27-beta</version><version>26.2.0.28-beta</version><version>26.2.0.95</version>
                <version>26.3.0.118</version><version>26.3.1.120</version>
                <version>26.3.0.76</version><version>26.3.0.118</version>
                <version>26.4.1.2-beta</version><version>26.4.1.10-beta</version>
                <version>26.4.1.07-beta</version><version>26.4.1.7-beta/other</version>
                <version>26.4.1.8-rc</version><version>26.4.0.34-beta</version>
            </versions>").unwrap();
            assert_eq!(versions(cache, "26.1").unwrap(), ["26.1.0.1-beta"]);
            assert_eq!(versions(cache, "26.1.2").unwrap(), ["26.1.2.130"]);
            assert_eq!(versions(cache, "26.2").unwrap(), ["26.2.0.27-beta"]);
            assert_eq!(versions(cache, "26.4").unwrap(), ["26.4.0.34-beta"]);
            assert_eq!(
                versions(cache, "26.3").unwrap(),
                [VERSION, "26.3.0.118", "26.3.0.76"]
            );
            assert_eq!(
                versions(cache, "26.4.1").unwrap(),
                ["26.4.1.10-beta", "26.4.1.2-beta"]
            );
        });
    }

    #[test]
    fn rejects_mismatched_or_unsafe_loader_coordinates() {
        let mut row: Instance = serde_json::from_str(
            r#"{"id":"test","name":"Test","version":"26.3","loader":{"type":"Vanilla"}}"#,
        )
        .unwrap();
        assert!(!supported(&row).unwrap());
        for v in ["26.3.0.118", VERSION] {
            row.loader = Loader::NeoForge(v.into());
            assert!(supported(&row).unwrap());
        }
        for v in [
            "26.4.1.7-beta",
            "26.3.0.1/..",
            "26.3.0.+1",
            "26.3.0.001",
            "26.3.0.1-beta-beta",
        ] {
            row.loader = Loader::NeoForge(v.into());
            assert!(supported(&row).is_err());
        }
        row.version = "26.4.1".into();
        row.loader = Loader::NeoForge("26.4.1.7-beta".into());
        assert!(supported(&row).unwrap());
        row.version = "1.21.11".into();
        row.loader = Loader::NeoForge("21.11.42".into());
        assert!(supported(&row).is_err());
    }

    #[test]
    fn overlays_replace_only_matching_modules_and_classifiers() {
        let file = |path: &str| Artifact {
            path: path.into(),
            url: String::new(),
            size: 1,
            sha1: String::new(),
        };
        let vanilla = [
            file("libraries/g/m/1/m-1.jar"),
            file("libraries/g/m/1/m-1-natives.jar"),
            file("versions/26.3/26.3.jar"),
        ];
        let overlay = [file("libraries/g/m/2/m-2.jar")];
        let root = Path::new("cache");
        assert_eq!(
            classpath(root, &overlay, &vanilla),
            [
                root.join(&overlay[0].path),
                root.join(&vanilla[1].path),
                root.join(&vanilla[2].path)
            ]
        );
    }
}
