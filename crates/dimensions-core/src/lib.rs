pub mod accounts;
pub mod assets;
pub mod continue_target;
pub mod curseforge;
mod diagnostics;
mod download;
mod fabric;
pub mod forge;
pub mod gradle;
pub mod gradle_project;
mod java;
mod jre;
pub mod library;
pub mod loader_catalog;
pub mod manifest;
pub mod media;
mod microsoft;
pub mod migration;
pub mod mod_queue;
pub mod modrinth;
pub mod mods;
pub mod neo;
mod neo_mod;
mod neo_patch;
pub mod network;
pub mod operation;
pub mod pack;
pub mod panorama;
pub mod preferences;
#[cfg(any(target_os = "linux", target_os = "macos"))]
mod process_stamp;
pub mod projects;
pub mod quilt;
pub mod removal;
pub mod requirements;
pub mod reuse;
pub mod run_config;
pub mod runtime;
pub mod server_book;
mod swap;
pub mod world_index;
mod world_trust;
pub mod worlds;

pub fn loader_versions(
    cache: &std::path::Path,
    game: &str,
    loader: &str,
) -> Result<Vec<String>, String> {
    if !manifest::supported_id(game) {
        return Err("Unsupported Minecraft version".into());
    }
    match loader {
        "fabric" => fabric::versions(cache, game).or_else(|error| {
            operation::checkpoint()?;
            let cached = download::cache_only(true, || fabric::versions(cache, game))?;
            if cached.is_empty() {
                Err(error)
            } else {
                Ok(cached)
            }
        }),
        "quilt" => quilt::versions(cache, game),
        "forge" => forge::versions(cache, game),
        "neoforge" => neo::versions(cache, game),
        // The last LiteLoader snapshots target 1.12.2, before our oldest client.
        "liteloader" => Ok(Vec::new()),
        _ => Err("Unsupported loader".into()),
    }
}

// Resolve the selected profile before publishing an instance from any source.
pub fn prepare_instance(
    cache: &std::path::Path,
    game: &str,
    loader: &library::Loader,
) -> Result<(), String> {
    use library::Loader;
    if !manifest::supported_id(game) {
        return Err("Unsupported Minecraft version".into());
    }
    // Bundled pins already identify the exact metadata even on a fresh offline install.
    if download::cache_only(true, || manifest::resolve(cache, game)).is_err() {
        manifest::resolve(cache, game)?;
    }
    match loader {
        Loader::Vanilla => (),
        Loader::Fabric(v) => {
            fabric::resolve(cache, game, v)?;
        }
        Loader::Quilt(v) => {
            quilt::resolve(cache, game, v)?;
        }
        Loader::Forge(v) if forge::pinned(game, v) => (),
        Loader::NeoForge(v)
            if download::cache_only(true, || neo::versions(cache, game))
                .is_ok_and(|versions| versions.contains(v))
                || neo::versions(cache, game)?.contains(v) => {}
        _ => {
            return Err(format!(
                "Unsupported {} version for Minecraft {game}",
                loader.name()
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historical_loaders_have_no_installable_release_on_modern_clients() {
        let tmp = tempfile::tempdir().unwrap();
        assert!(
            loader_versions(tmp.path(), "1.20.1", "liteloader")
                .unwrap()
                .is_empty()
        );
        assert!(loader_versions(tmp.path(), "1.12.2", "liteloader").is_err());
        assert!(loader_versions(tmp.path(), "1.20.1", "unknown").is_err());
        assert_eq!(std::fs::read_dir(tmp.path()).unwrap().count(), 0);
    }
}
