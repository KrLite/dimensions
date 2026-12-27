use crate::{
    download::{self, Artifact, Progress},
    library::{Instance, Loader},
    neo_patch,
};
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

pub const VERSION: &str = "26.3.0.119";
const INSTALLER_SHA256: &str = "59c2e0cc29382afba2935f8314e42d5f4ce8b22b361a7ed27a15cedcd21a7309";

pub(crate) fn supported(row: &Instance) -> Result<bool, String> {
    match &row.loader {
        Loader::NeoForge(v) if v == VERSION && row.version == "26.3" => Ok(true),
        Loader::NeoForge(v) => Err(format!(
            "Unsupported NeoForge {v} for Minecraft {}",
            row.version
        )),
        _ => Ok(false),
    }
}

#[derive(Deserialize)]
struct Profile {
    libraries: Vec<Library>,
}
#[derive(Deserialize)]
struct Library {
    name: String,
    downloads: Downloads,
}
#[derive(Deserialize)]
struct Downloads {
    artifact: Maven,
}
#[derive(Deserialize)]
struct Maven {
    path: String,
    url: String,
    size: u64,
    sha1: String,
}
impl Maven {
    fn file(self) -> Artifact {
        Artifact {
            path: Path::new("libraries").join(self.path),
            url: self.url,
            size: self.size,
            sha1: self.sha1,
        }
    }
}

// Pin the entire installer before trusting Maven paths, executable tools or patches.
fn plan(bytes: Vec<u8>) -> Result<(Vec<Artifact>, Artifact), String> {
    if format!("{:x}", Sha256::digest(&bytes)) != INSTALLER_SHA256 {
        return Err("NeoForge installer checksum mismatch".into());
    }
    let mut jar = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| e.to_string())?;
    let mut profile = |name: &str| -> Result<Profile, String> {
        serde_json::from_reader(jar.by_name(name).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())
    };
    let mut files: Vec<_> = profile("version.json")?
        .libraries
        .into_iter()
        .map(|l| l.downloads.artifact.file())
        .collect();
    let mut extra = profile("install_profile.json")?.libraries;
    let mut take = |name: &str| {
        extra
            .iter()
            .position(|l| l.name == name)
            .map(|i| extra.swap_remove(i).downloads.artifact.file())
            .ok_or_else(|| format!("Missing NeoForge library: {name}"))
    };
    files.push(take(&format!(
        "net.neoforged:neoforge:{VERSION}:universal"
    ))?);
    Ok((
        files,
        take("net.neoforged.installertools:installertools:4.0.17:fatjar")?,
    ))
}

pub(crate) fn install(
    cache: &Path,
    java: &Path,
    vanilla: &[Artifact],
    cancel: &AtomicBool,
    progress: &Progress<'_>,
) -> Result<Vec<PathBuf>, String> {
    let path = format!("net/neoforged/neoforge/{VERSION}/neoforge-{VERSION}-installer.jar");
    let installer = Artifact {
        path: Path::new("libraries").join(&path),
        url: format!("https://maven.neoforged.net/releases/{path}"),
        size: 3693624,
        sha1: "088eb0a44f7644ad86fd65a35f30e1c9ad27723d".into(),
    };
    download::fetch_game(
        cache,
        std::slice::from_ref(&installer),
        cancel,
        progress,
        false,
    )?;
    let installer = cache.join(installer.path);
    let (mut files, tool) = plan(fs::read(&installer).map_err(|e| e.to_string())?)?;
    let tool_path = cache.join(&tool.path);
    files.push(tool);
    download::fetch_game(cache, &files, cancel, progress, false)?;
    files.pop();
    let (client, libs) = vanilla.split_last().ok_or("Missing Minecraft client")?;
    neo_patch::patch(
        cache,
        java,
        &installer,
        &tool_path,
        &cache.join(&client.path),
        cancel,
    )?;
    // FML locates the patched client and universal jar under libraryDirectory.
    files.pop();
    // The only version override in this pinned pair is jspecify 1.0.1 over 1.0.0.
    let inherited = libs
        .iter()
        .filter(|f| !f.path.starts_with("libraries/org/jspecify/jspecify/1.0.0"));
    Ok(files
        .iter()
        .chain(inherited)
        .chain([client])
        .map(|f| cache.join(&f.path))
        .collect())
}

#[test]
fn rejects_unpinned_installer_before_parsing() {
    assert!(plan(vec![]).unwrap_err().contains("checksum"));
}
