use std::{collections::BTreeMap, sync::LazyLock, time::Duration};

use serde::Deserialize;
use ureq::Agent;

pub(crate) const NEOFORGE: &str =
    "https://maven.neoforged.net/releases/net/neoforged/neoforge/maven-metadata.xml";
const FORGE: &str = "https://maven.minecraftforge.net/net/minecraftforge/forge/maven-metadata.xml";
const INVALID: &str = "Invalid loader metadata";

pub fn versions(game: &str, loader: &str) -> Result<Vec<String>, String> {
    let catalog = Catalog::new(game, loader)?;
    let quilt_url;
    let url = match catalog {
        Catalog::NeoForge(_) => NEOFORGE,
        Catalog::Forge(_) => FORGE,
        Catalog::Quilt => {
            quilt_url = format!("https://meta.quiltmc.org/v3/versions/loader/{game}");
            &quilt_url
        }
    };
    catalog.parse(&metadata(url, loader)?)
}

pub(crate) const LIMIT: u64 = 4 * 1024 * 1024;

pub(crate) fn metadata(url: &str, loader: &str) -> Result<String, String> {
    fetch(url)
        .map_err(|e| format!("Could not fetch {loader} versions: {e}"))?
        .with_config()
        .limit(LIMIT)
        .read_to_string()
        .map_err(|_| INVALID.to_owned())
}

pub(crate) fn fetch(url: &str) -> Result<ureq::Body, String> {
    static AGENT: LazyLock<Agent> = LazyLock::new(|| {
        Agent::new_with_config(
            Agent::config_builder()
                .https_only(true)
                .max_redirects(0)
                .timeout_global(Some(Duration::from_secs(20)))
                .build(),
        )
    });
    if crate::download::offline() {
        return Err("Loader metadata is unavailable offline".into());
    }
    let response = AGENT.get(url).call().map_err(|e| e.to_string())?;
    if response.status() != 200 {
        return Err(format!(
            "Loader request failed (HTTP {})",
            response.status()
        ));
    }
    Ok(response.into_body())
}

enum Catalog<'a> {
    NeoForge(&'static str),
    Forge(&'a str),
    Quilt,
}

impl<'a> Catalog<'a> {
    fn new(game: &'a str, loader: &str) -> Result<Self, String> {
        if !crate::manifest::supported_id(game) {
            return Err("Unsupported Minecraft version".into());
        }
        match loader {
            "neoforge" if game == "1.21.11" => Ok(Self::NeoForge("21.11.")),
            "neoforge" => Ok(Self::NeoForge(
                neo_prefix(game).ok_or("Unsupported Minecraft version")?,
            )),
            "forge" => Ok(Self::Forge(game)),
            "quilt" => Ok(Self::Quilt),
            _ => Err("Unsupported mod loader".into()),
        }
    }

    fn parse(&self, body: &str) -> Result<Vec<String>, String> {
        let releases = match *self {
            Self::NeoForge(prefix) => maven(body, |version| {
                let build = number(version.strip_prefix(prefix)?)?;
                Some([0, 0, build])
            })?,
            Self::Forge(game) => maven(body, |version| {
                release(version.strip_prefix(game)?.strip_prefix('-')?)
            })?,
            Self::Quilt => quilt(body)?,
        };
        Ok(releases.into_values().rev().map(str::to_owned).collect())
    }
}

// Unobfuscated clients with the NeoForm 1 launch profile. Omitted game patches become 0.
pub(crate) fn neo_prefix(game: &str) -> Option<&'static str> {
    match game {
        "26.1" => Some("26.1.0."),
        "26.1.1" => Some("26.1.1."),
        "26.1.2" => Some("26.1.2."),
        "26.2" => Some("26.2.0."),
        "26.3" => Some("26.3.0."),
        "26.4" => Some("26.4.0."),
        "26.4.1" => Some("26.4.1."),
        _ => None,
    }
}

type Releases<'a> = BTreeMap<[u32; 3], &'a str>;

pub(crate) fn maven(
    xml: &str,
    key: impl Fn(&str) -> Option<[u32; 3]>,
) -> Result<Releases<'_>, String> {
    let (_, rest) = xml.split_once("<versions>").ok_or(INVALID)?;
    let (list, _) = rest.split_once("</versions>").ok_or(INVALID)?;
    let mut list = list.trim_start();
    let mut releases = Releases::new();
    while !list.is_empty() {
        let (value, rest) = list
            .strip_prefix("<version>")
            .and_then(|s| s.split_once("</version>"))
            .ok_or(INVALID)?;
        let version = value.trim();
        if let Some(key) = key(version) {
            releases.insert(key, version);
        }
        list = rest.trim_start();
    }
    Ok(releases)
}

fn quilt(json: &str) -> Result<Releases<'_>, String> {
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
    let entries: Vec<Entry<'_>> = serde_json::from_str(json).map_err(|_| INVALID)?;
    let mut releases = Releases::new();
    for Entry { loader } in entries {
        if loader.maven.strip_prefix("org.quiltmc:quilt-loader:") == Some(loader.version)
            && let Some(key) = release(loader.version)
        {
            releases.insert(key, loader.version);
        }
    }
    Ok(releases)
}

pub(crate) fn number(s: &str) -> Option<u32> {
    if s.len() > 10 || !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

fn release(version: &str) -> Option<[u32; 3]> {
    let (major, rest) = version.split_once('.')?;
    let (minor, patch) = rest.split_once('.')?;
    Some([number(major)?, number(minor)?, number(patch)?])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neoforge_matches_the_exact_game_patch_and_excludes_prereleases() {
        let xml = "<versions>
            <version>21.11.42</version><version>21.11.43-beta</version>
            <version>26.3.0.99</version><version>26.3.1.101</version>
            <version>26.3.0.100</version><version>26.3.0.99</version>
            <version>26.4.0.34</version><version>26.4.1.7-beta</version>
        </versions>";
        let versions = |game| Catalog::new(game, "neoforge").unwrap().parse(xml).unwrap();
        assert_eq!(versions("1.21.11"), ["21.11.42"]);
        assert_eq!(versions("26.3"), ["26.3.0.100", "26.3.0.99"]);
        assert!(versions("26.4.1").is_empty());
    }

    #[test]
    fn forge_retains_game_prefix_and_sorts_numerically() {
        let xml = "<versions>
            <version>26.4.1-68.0.9</version><version>26.4.10-69.0.1</version>
            <version>26.4.1-68.0.10</version><version>26.4.1-68.0.11-rc1</version>
            <version>26.4.1-68.0.12/other</version><version>26.4.1-68.1.0</version>
        </versions>";
        let catalog = Catalog::new("26.4.1", "forge").unwrap();
        assert_eq!(
            catalog.parse(xml).unwrap(),
            ["26.4.1-68.1.0", "26.4.1-68.0.10", "26.4.1-68.0.9"]
        );
        assert!(catalog.parse("<versions><version>26.4.1-68.1.0").is_err());
    }

    #[test]
    fn quilt_uses_only_matching_loader_release_coordinates() {
        let json = r#"[
            {"loader":{"version":"0.29.2","maven":"org.quiltmc:quilt-loader:0.29.2"}},
            {"loader":{"version":"0.31.0-beta.1","maven":"org.quiltmc:quilt-loader:0.31.0-beta.1"}},
            {"loader":{"version":"0.31.0","maven":"org.quiltmc:quilt-loader:0.30.0"}},
            {"loader":{"version":"0.30.2","maven":"org.quiltmc:quilt-loader:0.30.2"}}
        ]"#;
        assert_eq!(Catalog::Quilt.parse(json).unwrap(), ["0.30.2", "0.29.2"]);
        assert!(Catalog::Quilt.parse("{}").is_err());
    }

    #[test]
    fn rejects_unsupported_requests_before_fetching() {
        assert!(versions("26.3/other", "quilt").is_err());
        assert!(versions("1.21.11", "unknown").is_err());
    }
}
