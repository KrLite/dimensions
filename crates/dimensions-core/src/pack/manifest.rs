use std::{collections::HashSet, io};

use serde::Deserialize;

use super::{Files, Loader, Reference, validate_path};

pub(super) const INDEX: &str = "manifest.json";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Manifest {
    manifest_type: String,
    manifest_version: u32,
    name: String,
    version: String,
    minecraft: Minecraft,
    files: Vec<Reference>,
    overrides: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Minecraft {
    version: String,
    mod_loaders: Vec<ModLoader>,
}

#[derive(Deserialize)]
struct ModLoader {
    id: String,
    primary: bool,
}

impl Minecraft {
    fn loader(&self) -> io::Result<Loader> {
        if !crate::manifest::supported_id(&self.version) {
            return Err(io::Error::other("Unsupported Minecraft version"));
        }
        let entry = match self.mod_loaders.as_slice() {
            [] => return Ok(Loader::Vanilla),
            [entry] if entry.primary => entry,
            _ => return Err(io::Error::other("Conflicting CurseForge mod loaders")),
        };
        let numeric = |v: &str| {
            (3..=4).contains(&v.split('.').count())
                && v.split('.')
                    .all(|n| crate::loader_catalog::number(n).is_some())
        };
        match entry.id.split_once('-') {
            Some(("fabric", v)) if crate::fabric::valid_loader(v) => Ok(Loader::Fabric(v.into())),
            Some(("quilt", v)) if crate::quilt::valid_loader(v) => Ok(Loader::Quilt(v.into())),
            Some(("forge", v)) if numeric(v) => Ok(Loader::Forge(format!("{}-{v}", self.version))),
            Some(("neoforge", v)) if numeric(v.strip_suffix("-beta").unwrap_or(v)) => {
                Ok(Loader::NeoForge(v.into()))
            }
            _ => Err(io::Error::other(
                "Unsupported CurseForge mod loader version",
            )),
        }
    }
}

pub(super) fn parse(data: &[u8]) -> io::Result<(String, String, Loader, Files)> {
    let index: Manifest = serde_json::from_slice(data)
        .map_err(|_| io::Error::other("Invalid CurseForge manifest.json"))?;
    if index.manifest_type != "minecraftModpack"
        || index.manifest_version != 1
        || index.version.trim().is_empty()
        || index.version.chars().nth(256).is_some()
        || index.overrides.starts_with('.')
        || index.files.len() > 10_000
    {
        return Err(io::Error::other("Invalid CurseForge modpack manifest"));
    }
    validate_path(&index.overrides, 1)?;
    let loader = index.minecraft.loader()?;
    let mut projects = HashSet::new();
    let mut files = HashSet::new();
    for reference in &index.files {
        if reference.project == 0
            || reference.file == 0
            || !projects.insert(reference.project)
            || !files.insert(reference.file)
        {
            return Err(io::Error::other(
                "Invalid or duplicate CurseForge file reference",
            ));
        }
    }
    Ok((
        index.name,
        index.minecraft.version,
        loader,
        Files::CurseForge {
            files: index.files,
            overrides: index.overrides,
        },
    ))
}
