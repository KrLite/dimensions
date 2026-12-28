use super::*;
use sha2::{Digest, Sha256};

#[cfg(test)]
mod tests;

const MINECRAFT: &str = "net.minecraft";
const LWJGL: &str = "org.lwjgl3";
const INTERMEDIARY: &str = "net.fabricmc.intermediary";
const FABRIC: &str = "net.fabricmc.fabric-loader";
const QUILT: &str = "org.quiltmc.quilt-loader";
const FORGE: &str = "net.minecraftforge";
const NEOFORGE: &str = "net.neoforged";

fn v1() -> u32 {
    1
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Pack<'a> {
    #[serde(default = "v1")]
    format_version: u32,
    #[serde(borrow)]
    components: Vec<Object<Component<'a>>>,
}

// Only the v1 component references are portable. Inline patch fields (libraries,
// mainJar, etc.) must not disappear when Dimensions resolves the stock profile.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Component<'a> {
    uid: &'a str,
    #[serde(default)]
    version: &'a str,
    #[serde(default)]
    disabled: bool,
    #[serde(default)]
    dependency_only: bool,
    #[serde(default, rename = "important")]
    _important: bool,
    #[serde(default, rename = "cachedName")]
    _name: &'a str,
    #[serde(default, rename = "cachedVolatile", alias = "volatile")]
    _volatile: bool,
    #[serde(default)]
    cached_version: &'a str,
    #[serde(default)]
    cached_requires: Vec<Object<Constraint<'a>>>,
    #[serde(default)]
    cached_conflicts: Vec<Object<Constraint<'a>>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Constraint<'a> {
    uid: &'a str,
    #[serde(default)]
    equals: &'a str,
    #[serde(default)]
    suggests: &'a str,
}

impl Constraint<'_> {
    fn matches(&self, component: &Component) -> bool {
        self.uid == component.uid && (self.equals.is_empty() || self.equals == component.version)
    }
}

fn numeric(version: &str) -> bool {
    (3..=4).contains(&version.split('.').count())
        && version
            .split('.')
            .all(|part| crate::loader_catalog::number(part).is_some())
}

pub(super) fn components(json: &str) -> io::Result<(String, Loader)> {
    let Object(pack): Object<Pack> = serde_json::from_str(json)
        .map_err(|_| io::Error::other("Invalid or customized mmc-pack.json"))?;
    if pack.format_version != 1 {
        return Err(io::Error::other("Unsupported mmc-pack.json format"));
    }
    // At most Minecraft, LWJGL, Intermediary and one loader, in any order.
    if pack.components.len() > 4 {
        return Err(io::Error::other("Too many instance components"));
    }
    let entries = || pack.components.iter().map(|Object(c)| c);
    let game = entries()
        .find(|c| c.uid == MINECRAFT)
        .map(|c| c.version)
        .filter(|v| manifest::supported_id(v))
        .ok_or_else(|| io::Error::other("Missing or unsupported Minecraft version"))?;

    let mut loader = Loader::Vanilla;
    let mut intermediary = false;
    for (index, c) in entries().enumerate() {
        // Cached metadata can contradict a selection, but never supplies a missing pin.
        if c.disabled
            || (c.dependency_only && !matches!(c.uid, LWJGL | INTERMEDIARY))
            || entries().take(index).any(|other| other.uid == c.uid)
            || (!c.cached_version.is_empty() && c.cached_version != c.version)
            || c.cached_conflicts
                .iter()
                .any(|Object(r)| entries().any(|d| r.matches(d)))
        {
            return Err(io::Error::other(
                "Disabled or conflicting instance components",
            ));
        }
        for Object(requirement) in &c.cached_requires {
            let Some(dep) = entries().find(|d| requirement.matches(d)) else {
                return Err(io::Error::other("Unresolved instance dependency"));
            };
            // A manually selected LWJGL build cannot be represented by Loader.
            if !matches!(
                (c.uid, dep.uid),
                (MINECRAFT, LWJGL)
                    | (FABRIC | QUILT, INTERMEDIARY)
                    | (INTERMEDIARY | FABRIC | QUILT | FORGE | NEOFORGE, MINECRAFT)
            ) || (dep.uid == LWJGL
                && !requirement.suggests.is_empty()
                && requirement.suggests != dep.version)
            {
                return Err(io::Error::other("Unsupported instance dependency"));
            }
        }

        let v = c.version;
        loader = match c.uid {
            MINECRAFT => continue,
            LWJGL
                if v.is_empty()
                    || (v.starts_with("3.") && numeric(v.strip_suffix("-mojang").unwrap_or(v))) =>
            {
                continue;
            }
            INTERMEDIARY if v.is_empty() || v == game => {
                intermediary = true;
                continue;
            }
            _ if loader != Loader::Vanilla => {
                return Err(io::Error::other("Conflicting instance components"));
            }
            FABRIC if crate::fabric::valid_loader(v) => Loader::Fabric(v.into()),
            QUILT if crate::quilt::valid_loader(v) => Loader::Quilt(v.into()),
            FORGE if numeric(v) => Loader::Forge(format!("{game}-{v}")),
            NEOFORGE if numeric(v.strip_suffix("-beta").unwrap_or(v)) => Loader::NeoForge(v.into()),
            _ => {
                return Err(io::Error::other(
                    "Unsupported instance component or version",
                ));
            }
        };
    }
    if intermediary && !matches!(loader, Loader::Fabric(_) | Loader::Quilt(_)) {
        return Err(io::Error::other("Intermediary requires Fabric or Quilt"));
    }
    Ok((game.into(), loader))
}

fn settings(cfg: &str) -> io::Result<(String, Option<u32>)> {
    let name = instance_name(cfg)?;
    let mut general = true;
    let (mut named, mut kind, mut latest, mut enabled, mut max) = (None, None, None, None, None);
    let mut native_override = None;
    let mut native_library = false;
    for line in cfg.trim_start_matches('\u{feff}').lines().map(str::trim) {
        if line.starts_with('[') {
            general = line == "[General]";
        } else if general && let Some((key, value)) = line.split_once('=') {
            let field = match key.trim() {
                "name" => &mut named,
                "InstanceType" => &mut kind,
                "UseLatestMinecraftVersion" => &mut latest,
                "OverrideMemory" => &mut enabled,
                "MaxMemAlloc" => &mut max,
                "OverrideNativeWorkarounds" => &mut native_override,
                "UseNativeOpenAL" | "UseNativeGLFW" | "UseNativeSDL" => {
                    native_library |= !matches!(value.trim(), "false" | "0");
                    continue;
                }
                _ => continue,
            };
            if field.replace(value.trim()).is_some() {
                return Err(io::Error::other("Duplicate setting in instance.cfg"));
            }
        }
    }
    if !matches!(kind, None | Some("" | "OneSix" | "Nostalgia"))
        || !matches!(latest, None | Some("false" | "0"))
    {
        return Err(io::Error::other(
            "Unsupported instance type or automatic version",
        ));
    }
    if native_library && !matches!(native_override, None | Some("false" | "0")) {
        return Err(io::Error::other(
            "Custom native libraries are not supported",
        ));
    }
    let memory = if enabled == Some("true") {
        max.and_then(|s| s.parse().ok())
            .filter(|m| (1024..=32768).contains(m))
    } else {
        None
    };
    Ok((name, memory))
}

fn reject_overrides(source: &Path) -> io::Result<()> {
    // A local patch takes precedence even over a recognized uid and version.
    for dir in ["patches", "libraries", "jarmods", "instMods"] {
        let path = source.join(dir);
        if let Some(stamp) = optional(&path)?
            && (!stamp.directory || fs::read_dir(&path)?.next().is_some())
        {
            return Err(io::Error::other(
                "Custom instance patches or libraries are not supported",
            ));
        }
    }
    for file in ["custom.json", "version.json"] {
        if optional(&source.join(file))?.is_some() {
            return Err(io::Error::other(
                "Legacy instance overrides are not supported",
            ));
        }
    }
    Ok(())
}

pub(super) fn candidates(source: &Path) -> io::Result<Vec<Candidate>> {
    if !source.is_absolute() {
        return Err(io::Error::other("Expected an absolute instance path"));
    }
    Stamp::directory(source)?;
    let pack = source.join("mmc-pack.json");
    if optional(&pack)?.is_none() {
        return Ok(Vec::new());
    }
    let cfg = source.join("instance.cfg");
    let (version, loader) = components(&read_metadata(&pack)?)?;
    let (name, memory) = settings(&read_metadata(&cfg)?)?;
    reject_overrides(source)?;
    let hidden = source.join(".minecraft");
    let plain = source.join("minecraft");
    let game = match (optional(&hidden)?, optional(&plain)?) {
        (Some(s), None) if s.directory => hidden,
        (None, Some(s)) if s.directory => plain,
        _ => {
            return Err(io::Error::other(
                "Select an instance with one Minecraft directory",
            ));
        }
    };
    Ok(vec![Candidate {
        key: format!(
            "mmc:{:x}",
            Sha256::digest(source.as_os_str().as_encoded_bytes())
        ),
        name,
        version,
        loader,
        memory,
        format: "mmc-pack.json",
        game,
        descriptors: vec![pack, cfg],
        shared: false,
    }])
}
