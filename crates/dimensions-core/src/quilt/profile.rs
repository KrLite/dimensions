use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use ureq::Agent;

use super::{Artifact, FABRIC, INVALID, MAIN, PINNED, QUILT, get, jar};

#[derive(Deserialize, Serialize)]
pub(super) struct Profile {
    loader: Component,
    hashed: Option<Component>,
    intermediary: Option<Intermediary>,
    #[serde(rename = "launcherMeta")]
    launcher: Launcher,
}

#[derive(Deserialize, Serialize)]
struct Component {
    version: String,
    maven: String,
    file_size: u64,
    hashes: Hashes,
}

#[derive(Deserialize, Serialize)]
struct Hashes {
    sha1: String,
}

#[derive(Deserialize, Serialize)]
struct Intermediary {
    version: String,
    maven: String,
    digest: Option<Digest>,
}

#[derive(Deserialize, Serialize)]
struct Launcher {
    version: u32,
    min_java_version: u32,
    #[serde(rename = "mainClass")]
    main: Main,
    libraries: Libraries,
}

#[derive(Deserialize, Serialize)]
struct Main {
    client: String,
}

#[derive(Deserialize, Serialize)]
struct Libraries {
    common: Vec<Library>,
    client: Vec<Library>,
}

#[derive(Deserialize, Serialize)]
struct Library {
    name: String,
    url: String,
    digest: Option<Digest>,
}

#[derive(Deserialize, Serialize)]
struct Digest {
    size: u64,
    sha1: String,
}

fn checked(maven: &str, path: &str, size: u64, sha1: &str) -> Result<Artifact, String> {
    if !(1..=64 * 1024 * 1024).contains(&size)
        || sha1.len() != 40
        || !sha1.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err(format!("Invalid size or SHA-1 for {path}"));
    }
    Ok(jar(maven, path, size, sha1))
}

impl Component {
    fn artifact(&self, name: &str, version: &str) -> Result<Artifact, String> {
        if self.version != version || self.maven != format!("org.quiltmc:{name}:{version}") {
            return Err(INVALID.into());
        }
        let path = format!("org/quiltmc/{name}/{version}/{name}-{version}.jar");
        if let Some(&(_, _, size, sha1)) = PINNED.iter().find(|&&(_, p, ..)| p == path)
            && (size != self.file_size || !self.hashes.sha1.eq_ignore_ascii_case(sha1))
        {
            return Err(INVALID.into());
        }
        checked(QUILT, &path, self.file_size, &self.hashes.sha1)
    }
}

// Quilt Meta supplies hashes for the loader and hashed mappings only. Keep
// Maven's missing verification data with the profile, never local paths.
fn dependency(
    agent: Option<&Agent>,
    maven: &str,
    path: &str,
    digest: &mut Option<Digest>,
) -> Result<Artifact, String> {
    if let Some(&(_, _, size, sha1)) = PINNED
        .iter()
        .find(|&&(base, p, ..)| base == maven && p == path)
    {
        return Ok(jar(maven, path, size, sha1));
    }
    if let Some(agent) = agent {
        let url = format!("{maven}/{path}");
        let response = agent
            .head(&url)
            .header("Accept-Encoding", "identity")
            .call()
            .map_err(|e| format!("Could not fetch {url}: {e}"))?;
        if response.status() != 200 {
            return Err(format!(
                "Could not fetch {url} (HTTP {})",
                response.status()
            ));
        }
        let size = response
            .headers()
            .get("Content-Length")
            .and_then(|n| n.to_str().ok()?.parse().ok())
            .ok_or(INVALID)?;
        let mut sha1 = get(agent, &format!("{url}.sha1"))?
            .with_config()
            .limit(128)
            .read_to_string()
            .map_err(|_| INVALID)?;
        sha1.truncate(sha1.trim_end().len());
        *digest = Some(Digest { size, sha1 });
    }
    let digest = digest.as_ref().ok_or(INVALID)?;
    checked(maven, path, digest.size, &digest.sha1)
}

fn segment(value: &str) -> bool {
    (1..=100).contains(&value.len())
        && !value.starts_with('.')
        && !value.ends_with('.')
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'+' | b'.'))
}

impl Profile {
    pub(super) fn artifacts(
        &mut self,
        game: &str,
        loader: &str,
        agent: Option<&Agent>,
    ) -> Result<Vec<Artifact>, String> {
        let Libraries { common, client } = &mut self.launcher.libraries;
        let count = common.len() + client.len();
        let java = crate::manifest::java_major(game).ok_or(INVALID)?;
        if self.launcher.version != 2
            || !(1..=java).contains(&self.launcher.min_java_version)
            || self.launcher.main.client != MAIN
            || common.is_empty()
            || count > 64
        {
            return Err(INVALID.into());
        }
        let loader = self.loader.artifact("quilt-loader", loader)?;
        let mappings = match (java == 21, &self.hashed, &mut self.intermediary) {
            (true, Some(hashed), Some(intermediary))
                if intermediary.version == game
                    && intermediary.maven == format!("net.fabricmc:intermediary:{game}") =>
            {
                Some((hashed.artifact("hashed", game)?, intermediary))
            }
            (false, None, None) => None,
            _ => return Err(INVALID.into()),
        };
        let mut files = Vec::with_capacity(count + if mappings.is_some() { 3 } else { 1 });
        let mut modules = HashSet::with_capacity(count);
        for lib in common.iter_mut().chain(client) {
            let (module, version) = lib.name.rsplit_once(':').ok_or(INVALID)?;
            let (group, name) = module.split_once(':').ok_or(INVALID)?;
            let (maven, prefix) = match group {
                "org.quiltmc" => (QUILT, "org/quiltmc"),
                "org.ow2.asm" => (FABRIC, "org/ow2/asm"),
                "net.fabricmc" => (FABRIC, "net/fabricmc"),
                _ => return Err(INVALID.into()),
            };
            if lib.url.strip_suffix('/').unwrap_or(&lib.url) != maven
                || !segment(name)
                || !segment(version)
                || matches!(name, "quilt-loader" | "hashed" | "intermediary")
                || !modules.insert(module)
            {
                return Err(INVALID.into());
            }
            let path = format!("{prefix}/{name}/{version}/{name}-{version}.jar");
            files.push(dependency(agent, maven, &path, &mut lib.digest)?);
        }
        files.push(loader);
        if let Some((hashed, intermediary)) = mappings {
            files.push(hashed);
            let path = format!("net/fabricmc/intermediary/{game}/intermediary-{game}.jar");
            files.push(dependency(agent, FABRIC, &path, &mut intermediary.digest)?);
        }
        Ok(files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{download, quilt};
    use serde_json::json;

    fn profile() -> Profile {
        serde_json::from_value(json!({
            "loader": {
                "version": "0.30.1", "maven": "org.quiltmc:quilt-loader:0.30.1",
                "file_size": 3149891, "hashes": {"sha1": "2fa21d6438f63c8dd40f2e81290b0a09de1442b3"}
            },
            "launcherMeta": {
                "version": 2, "min_java_version": 8,
                "mainClass": {"client": MAIN},
                "libraries": {
                    "common": [{"name": "org.quiltmc:quilt-json5:1.0.4+final", "url": format!("{QUILT}/")}],
                    "client": [{"name": "org.ow2.asm:asm:9.10.1", "url": FABRIC}],
                    "development": [{"name": "dev-only"}], "server": [{"name": "server-only"}]
                }
            }
        })).unwrap()
    }

    #[test]
    fn selected_client_uses_both_mappings_only_before_26() {
        let mut profile = profile();
        let files = profile.artifacts("26.4.1", "0.30.1", None).unwrap();
        assert_eq!(files.len(), 3);
        assert!(files[0].url.ends_with("/quilt-json5-1.0.4+final.jar"));
        assert!(files[1].url.ends_with("/asm-9.10.1.jar"));
        assert!(files[2].url.ends_with("/quilt-loader-0.30.1.jar"));
        assert!(profile.artifacts("1.21.11", "0.30.1", None).is_err());
        profile.hashed = Some(
            serde_json::from_value(json!({
                "version": "1.21.11", "maven": "org.quiltmc:hashed:1.21.11",
                "file_size": 1103658, "hashes": {"sha1": "56aa2b39b149ce19c6ea86324198e4829e09a4c6"}
            }))
            .unwrap(),
        );
        profile.intermediary = Some(
            serde_json::from_value(json!({
                "version": "1.21.11", "maven": "net.fabricmc:intermediary:1.21.11"
            }))
            .unwrap(),
        );
        assert!(profile.artifacts("1.21.11", "0.30.1", None).is_err());
        profile.intermediary.as_mut().unwrap().digest = Some(Digest {
            size: 797685,
            sha1: "f1e2033afc8b637150c223b2bfd352d37544bc96".into(),
        });
        assert!(profile.artifacts("26.3", "0.30.1", None).is_err());
        let dir = tempfile::tempdir().unwrap();
        quilt::store(
            dir.path(),
            "versions/quilt/1.21.11/0.30.1.json",
            "1.21.11",
            &profile,
        )
        .unwrap();
        let files =
            download::cache_only(true, || quilt::resolve(dir.path(), "1.21.11", "0.30.1")).unwrap();
        assert_eq!(
            files[3].url,
            format!("{QUILT}/org/quiltmc/hashed/1.21.11/hashed-1.21.11.jar")
        );
        assert_eq!(
            files[4].url,
            format!("{FABRIC}/net/fabricmc/intermediary/1.21.11/intermediary-1.21.11.jar")
        );
    }

    #[test]
    fn rejects_changed_coordinates_sources_and_verification_data() {
        let invalid = |mut p: Profile| assert!(p.artifacts("26.3", "0.30.1", None).is_err());
        let mut p = profile();
        p.loader.maven = "org.quiltmc:quilt-loader:0.30.2".into();
        invalid(p);
        let mut p = profile();
        p.launcher.main.client = "other.Main".into();
        invalid(p);
        let mut p = profile();
        p.launcher.libraries.client[0].url = "https://maven.fabricmc.net.example.org/".into();
        invalid(p);
        let mut p = profile();
        p.launcher.libraries.common[0].name = "org.quiltmc:../escape:1.0".into();
        invalid(p);
        let mut p = profile();
        p.loader.file_size = 0;
        invalid(p);
        let mut p = profile();
        p.loader.hashes.sha1 = "x".repeat(40);
        invalid(p);
    }
}
