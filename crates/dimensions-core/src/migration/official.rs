use super::*;
use serde::de::{self, IgnoredAny, MapAccess, Visitor};
use sha1::Sha1;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};

mod loaders;
mod mojang;
#[cfg(test)]
mod tests;

const FILES: [&str; 2] = [
    "launcher_profiles.json",
    "launcher_profiles_microsoft_store.json",
];

#[derive(Deserialize)]
struct Launcher {
    // Do not materialize other top-level objects (including legacy login data).
    #[serde(deserialize_with = "profiles")]
    profiles: BTreeMap<String, Profile>,
}

fn profiles<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<BTreeMap<String, Profile>, D::Error> {
    struct Profiles;
    impl<'de> Visitor<'de> for Profiles {
        type Value = BTreeMap<String, Profile>;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("a launcher profiles object")
        }

        fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut profiles = BTreeMap::new();
            while let Some((key, profile)) = map.next_entry()? {
                if profiles.insert(key, profile).is_some() {
                    return Err(de::Error::custom("Duplicate launcher profile"));
                }
            }
            Ok(profiles)
        }
    }
    deserializer.deserialize_map(Profiles)
}

#[derive(Default)]
struct Profile {
    name: Option<String>,
    version: Option<String>,
    game: Option<String>,
    kind: Option<String>,
    unsupported: bool,
}

impl<'de> Deserialize<'de> for Profile {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Fields;
        impl<'de> Visitor<'de> for Fields {
            type Value = Profile;

            fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str("a launcher installation")
            }

            fn visit_map<M: MapAccess<'de>>(self, mut map: M) -> Result<Profile, M::Error> {
                let mut profile = Profile::default();
                while let Some(field) = map.next_key::<String>()? {
                    let slot = match field.as_str() {
                        "name" => &mut profile.name,
                        "lastVersionId" => &mut profile.version,
                        "gameDir" => &mut profile.game,
                        "type" => &mut profile.kind,
                        other => {
                            // Ignore launcher preferences without decoding their values. Reject
                            // account-bearing or otherwise extended installations individually.
                            profile.unsupported |= !matches!(
                                other,
                                "created"
                                    | "lastUsed"
                                    | "icon"
                                    | "resolution"
                                    | "javaDir"
                                    | "javaArgs"
                                    | "logConfig"
                                    | "logConfigIsXML"
                            );
                            map.next_value::<IgnoredAny>()?;
                            continue;
                        }
                    };
                    if slot.replace(map.next_value()?).is_some() {
                        return Err(de::Error::custom("Duplicate installation field"));
                    }
                }
                Ok(profile)
            }
        }
        deserializer.deserialize_map(Fields)
    }
}

fn game_dir(source: &Path, raw: &str) -> io::Result<Option<PathBuf>> {
    if raw
        .split(std::path::is_separator)
        .any(|p| matches!(p, "." | ".."))
    {
        return Ok(None);
    }
    let path = Path::new(raw);
    let relative = if path.is_absolute() {
        let suffix = path.strip_prefix(source).ok();
        // The parent canonicalizes the selection; Windows adds a verbatim drive prefix.
        #[cfg(windows)]
        let suffix = suffix.or_else(|| {
            let drive = source.to_str()?.strip_prefix(r"\\?\")?;
            path.strip_prefix(drive).ok()
        });
        let Some(suffix) = suffix else {
            return Ok(None);
        };
        suffix
    } else {
        path
    };
    let mut game = source.to_owned();
    for component in relative.components() {
        let std::path::Component::Normal(part) = component else {
            return Ok(None);
        };
        if !part.to_str().is_some_and(safe_component) {
            return Ok(None);
        }
        game.push(part);
        match Stamp::directory(&game) {
            Ok(_) => (),
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e),
        }
    }
    Ok(Some(game))
}

struct Installed {
    version: String,
    loader: Loader,
    descriptors: Vec<PathBuf>,
}

fn metadata(versions: &Path, id: &str) -> io::Result<Option<(PathBuf, String)>> {
    let folder = versions.join(id);
    let path = folder.join(format!("{id}.json"));
    match Stamp::directory(&folder).and_then(|_| read_metadata(&path)) {
        Ok(json) => Ok(Some((path, json))),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

fn installed(versions: &Path, id: &str) -> io::Result<Option<Installed>> {
    let vanilla = mojang::sha1(id);
    if !safe_component(id) || (vanilla.is_none() && !loaders::recognizes(id)) {
        return Ok(None);
    }
    let Some((path, json)) = metadata(versions, id)? else {
        return Ok(None);
    };
    let mut descriptors = vec![path];
    let (version, loader) = if let Some(expected) = vanilla {
        // Checking only id and mainClass would also accept a replaced client or extra jars.
        if !manifest::supported_id(id) || format!("{:x}", Sha1::digest(json)) != expected {
            return Ok(None);
        }
        (id, Loader::Vanilla)
    } else {
        let Some((game, loader)) = loaders::identify(id, &json) else {
            return Ok(None);
        };
        let Some(expected) = mojang::sha1(game) else {
            return Ok(None);
        };
        if !manifest::supported_id(game) {
            return Ok(None);
        }
        // Installers can write the overlay before the launcher downloads the vanilla
        // client. An existing parent must be the actual Mojang version, never a chain.
        if let Some((parent, base)) = metadata(versions, game)? {
            if format!("{:x}", Sha1::digest(base)) != expected {
                return Ok(None);
            }
            descriptors.push(parent);
        }
        (game, loader)
    };
    Ok(Some(Installed {
        version: version.to_owned(),
        loader,
        descriptors,
    }))
}

pub(super) fn candidates(source: &Path) -> io::Result<Vec<Candidate>> {
    if !source.is_absolute()
        || source
            .components()
            .any(|c| c == std::path::Component::ParentDir)
    {
        return Ok(Vec::new());
    }
    Stamp::directory(source)?;
    let mut launchers = Vec::new();
    for file in FILES {
        let path = source.join(file);
        if optional(&path)?.is_some() {
            let json = read_metadata(&path)?;
            let launcher: Launcher = json
                .trim_start()
                .starts_with('{')
                .then(|| serde_json::from_str(&json).ok())
                .flatten()
                .ok_or_else(|| io::Error::other("Invalid Minecraft Launcher profiles"))?;
            launchers.push((path, launcher));
        }
    }
    let versions = source.join("versions");
    if launchers.is_empty() || optional(&versions)?.is_none() {
        return Ok(Vec::new());
    }
    Stamp::directory(&versions)?;
    let mut selected = HashMap::new();
    let mut uses = HashMap::new();
    let mut result = Vec::new();
    for (path, launcher) in &launchers {
        for (key, profile) in &launcher.profiles {
            let Some(game) = game_dir(source, profile.game.as_deref().unwrap_or_default())? else {
                continue;
            };
            // Dynamic or unsupported installations may still use the same saves.
            // Group aliases by their resolved directory, retaining the selected
            // path spelling for descriptor and destination containment checks.
            *uses.entry(game.canonicalize()?).or_insert(0usize) += 1;
            let Some(id) = profile.version.as_deref() else {
                continue;
            };
            if key.is_empty()
                || profile.unsupported
                || profile.kind.as_deref().is_some_and(|kind| kind != "custom")
            {
                continue;
            }
            let entry = match selected.entry(id) {
                std::collections::hash_map::Entry::Vacant(v) => v.insert(installed(&versions, id)?),
                std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
            };
            let Some(installation) = entry else { continue };
            let name = profile
                .name
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .unwrap_or(id);
            if name.chars().any(char::is_control) {
                continue;
            }
            // The raw map key may be a UUID, user name or email. It is never a display name.
            let digest = Sha256::new()
                .chain_update(path.file_name().unwrap().as_encoded_bytes())
                .chain_update([0])
                .chain_update(key)
                .finalize();
            result.push(Candidate {
                key: format!("official:{digest:x}"),
                name: name.to_owned(),
                version: installation.version.clone(),
                loader: installation.loader.clone(),
                memory: None,
                format: "Minecraft Launcher",
                game,
                descriptors: launchers
                    .iter()
                    .map(|(path, _)| path.clone())
                    .chain(installation.descriptors.iter().cloned())
                    .collect(),
                shared: false,
            });
        }
    }
    for candidate in &mut result {
        candidate.shared =
            candidate.game == source || uses.get(&candidate.game.canonicalize()?) != Some(&1);
    }
    Ok(result)
}
