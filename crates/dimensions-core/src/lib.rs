//! Home launch selection. History is supplied newest first.

pub mod accounts;
pub mod assets;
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
mod microsoft;
pub mod migration;
pub mod modrinth;
pub mod mods;
pub mod neo;
mod neo_mod;
mod neo_patch;
pub mod network;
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
pub mod runtime;
pub mod server_book;
mod swap;
pub mod world_index;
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
                || neo::versions(cache, game)?.contains(v) =>
        {
            ()
        }
        _ => {
            return Err(format!(
                "Unsupported {} version for Minecraft {game}",
                loader.name()
            ));
        }
    }
    Ok(())
}

pub fn runtime_memory_mb() -> u32 {
    #[cfg(unix)]
    {
        // SAFETY: sysconf only queries fixed system properties.
        let (pages, size) = unsafe {
            (
                libc::sysconf(libc::_SC_PHYS_PAGES),
                libc::sysconf(libc::_SC_PAGESIZE),
            )
        };
        if pages > 0 && size > 0 {
            return ((pages as u64 * size as u64) >> 20) as u32;
        }
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut state = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: the initialized size matches the supplied output buffer.
        if unsafe { GlobalMemoryStatusEx(&mut state) } != 0 {
            return (state.ullTotalPhys >> 20) as u32;
        }
    }
    0
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target<'a> {
    Instance(&'a str),
    World(&'a str),
    Server(&'a str),
}

pub enum Outcome {
    Failed,
    InstanceStarted,
    TargetEntered,
}

pub enum SessionKind {
    Regular,
    Temporary,
    Development,
}

pub struct Launch<'a> {
    pub instance: &'a str,
    pub target: Target<'a>,
    pub kind: SessionKind,
    pub outcome: Outcome,
}

pub fn continue_target<'a>(
    pinned: Option<Target<'a>>,
    history: &[Launch<'a>],
) -> Option<Target<'a>> {
    pinned.or_else(|| {
        history
            .iter()
            .find_map(|launch| match (&launch.kind, &launch.outcome) {
                (SessionKind::Regular, Outcome::TargetEntered) => Some(launch.target),
                (SessionKind::Regular, Outcome::InstanceStarted) => {
                    Some(Target::Instance(launch.instance))
                }
                _ => None,
            })
    })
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

    #[test]
    fn only_confirmed_regular_play_promotes_a_world() {
        let launch = |kind, outcome| Launch {
            instance: "fabric",
            target: Target::World("valley"),
            kind,
            outcome,
        };
        let history = [
            launch(SessionKind::Regular, Outcome::Failed),
            launch(SessionKind::Development, Outcome::TargetEntered),
            launch(SessionKind::Temporary, Outcome::TargetEntered),
            launch(SessionKind::Regular, Outcome::InstanceStarted),
            launch(SessionKind::Regular, Outcome::TargetEntered),
        ];
        assert_eq!(continue_target(None, &history[..3]), None);
        assert_eq!(
            continue_target(None, &history),
            Some(Target::Instance("fabric"))
        );
        assert_eq!(
            continue_target(None, &history[4..]),
            Some(Target::World("valley"))
        );
        let pin = Some(Target::Server("offline"));
        assert_eq!(continue_target(pin, &history), pin);
    }
}
