use super::*;
use serde::de::IgnoredAny;
use sha2::{Digest, Sha256};

#[derive(Deserialize)]
struct Profile {
    install_stage: String,
    metadata: Object<ProfileMetadata>,
    memory: Option<Object<Memory>>,
    #[serde(rename = "projects")]
    _projects: Object<IgnoredAny>,
}

#[derive(Deserialize)]
struct ProfileMetadata {
    name: String,
    game_version: String,
    loader: String,
    loader_version: Option<Object<LoaderVersion>>,
}

#[derive(Deserialize)]
struct LoaderVersion {
    id: String,
}

#[derive(Deserialize)]
struct Memory {
    maximum: u32,
}

pub(super) fn candidates(source: &Path) -> io::Result<Vec<Candidate>> {
    if !source.is_absolute() {
        return Err(io::Error::other("Select an absolute Modrinth profile path"));
    }
    Stamp::directory(source)?;
    // Like Theseus's read_profile_from_dir, use the selected folder, never
    // the stored path. Modern database-only instances have no local descriptor.
    let path = source.join("profile.json");
    let json = match read_metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        result => result?,
    };
    let Object(profile): Object<Profile> = serde_json::from_str(&json)
        .map_err(|_| io::Error::other("Invalid Modrinth profile.json"))?;
    if profile.install_stage != "installed" {
        return Err(io::Error::other("Modrinth profile is not fully installed"));
    }
    let Object(ProfileMetadata {
        name,
        game_version: version,
        loader,
        loader_version,
    }) = profile.metadata;
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err(io::Error::other("Invalid Modrinth profile name"));
    }
    if !manifest::supported_id(&version) {
        return Err(io::Error::other("Unsupported Minecraft version"));
    }
    // Use the resolved v0 manifest ID, not the URL or a moving release tag.
    // Legacy NeoForge IDs predate the game versions supported by Dimensions.
    let loader = match (loader.as_str(), loader_version.map(|v| v.0.id)) {
        ("vanilla", None) => Loader::Vanilla,
        ("fabric", Some(id)) if crate::fabric::valid_loader(&id) => Loader::Fabric(id),
        ("quilt", Some(id)) if crate::quilt::valid_loader(&id) => Loader::Quilt(id),
        ("forge", Some(id)) if crate::forge::pinned(&version, &id) => Loader::Forge(id),
        _ => return Err(io::Error::other("Unsupported Modrinth loader or version")),
    };
    let memory = profile
        .memory
        .map(|m| m.0.maximum)
        .filter(|m| (1024..=32768).contains(m));
    let identity = Sha256::digest(source.as_os_str().as_encoded_bytes());
    Ok(vec![Candidate {
        key: format!("modrinth:{identity:x}"),
        name,
        version,
        loader,
        memory,
        format: "Modrinth App (legacy)",
        game: source.to_owned(),
        descriptors: vec![path],
        shared: false,
    }])
}

#[cfg(test)]
mod tests;
