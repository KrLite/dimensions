use std::{collections::BTreeMap, env::consts, fmt, path::PathBuf};

use serde::{Deserialize, Deserializer, de};

use crate::download::Artifact;

const VERSION: &str = "26.4.1";
const INDEX: &str = "36";
const META: &str = "https://piston-meta.mojang.com/v1/packages";

pub fn version() -> Artifact {
    let sha1 = "2e78ccd27d8b41f8450ba452a9d47689ee544578";
    Artifact {
        path: format!("versions/{VERSION}/{VERSION}.json").into(),
        url: format!("{META}/{sha1}/{VERSION}.json"),
        size: 47_944,
        sha1: sha1.into(),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Version {
    id: String,
    main_class: String,
    java_version: JavaVersion,
    asset_index: Download,
    downloads: Downloads,
    libraries: Vec<Library>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct JavaVersion {
    major_version: u32,
    component: String,
}

#[derive(Deserialize)]
struct Downloads {
    client: Download,
}

#[derive(Deserialize)]
struct Library {
    name: String,
    downloads: LibraryDownloads,
    rules: Option<Vec<Rule>>,
}

#[derive(Deserialize)]
struct LibraryDownloads {
    artifact: Download,
}

#[derive(Deserialize)]
struct Download {
    id: Option<String>,
    path: Option<String>,
    url: String,
    sha1: String,
    size: u64,
}

fn valid_hash(hash: &str) -> bool {
    hash.len() == 40 && hash.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Download {
    fn artifact(self, path: PathBuf) -> Result<Artifact, String> {
        if !valid_hash(&self.sha1) {
            return Err(format!("Invalid SHA-1 for {}", path.display()));
        }
        Ok(Artifact {
            path,
            url: self.url,
            size: self.size,
            sha1: self.sha1,
        })
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Rule {
    action: Action,
    os: Option<Os>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Action {
    Allow,
    Disallow,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Os {
    name: Option<String>,
    arch: Option<String>,
}

struct Platform {
    os: &'static str,
    native: &'static str,
    netty: Option<&'static str>,
    arm: bool,
}

impl Platform {
    fn new(os: &str, arch: &str) -> Result<Self, String> {
        // 26.4.1 ships ARM Netty for Linux, but no Linux ARM LWJGL runtime.
        let (os, native, netty) = match (os, arch) {
            ("macos", "aarch64") => ("osx", "natives-macos-arm64", Some("osx-aarch_64")),
            ("macos", "x86_64") => ("osx", "natives-macos", Some("osx-x86_64")),
            ("windows", "aarch64") => ("windows", "natives-windows-arm64", None),
            ("windows", "x86_64") => ("windows", "natives-windows", None),
            ("linux", "x86_64") => ("linux", "natives-linux", Some("linux-x86_64")),
            _ => return Err(format!("Minecraft {VERSION} does not support {os}/{arch}")),
        };
        Ok(Self {
            os,
            native,
            netty,
            arm: arch == "aarch64",
        })
    }

    fn allows(&self, library: &Library) -> bool {
        if let Some(rules) = &library.rules {
            let last = rules.iter().rev().find(|rule| {
                rule.os.as_ref().is_none_or(|os| {
                    os.name.as_deref().is_none_or(|name| name == self.os)
                        && os.arch.as_deref().is_none_or(|arch| match arch {
                            "aarch64" | "arm64" => self.arm,
                            "amd64" | "x86_64" | "x64" => !self.arm,
                            _ => false,
                        })
                })
            });
            if !last.is_some_and(|rule| matches!(rule.action, Action::Allow)) {
                return false;
            }
        }
        // The OS rules alone select both architectures for LWJGL, jtracy and Netty.
        match library.name.split(':').nth(3) {
            None => true,
            Some(classifier) => classifier == self.native || Some(classifier) == self.netty,
        }
    }
}

impl Library {
    fn artifact(self) -> Result<Artifact, String> {
        let file = self.downloads.artifact;
        let invalid = || format!("Invalid library path or URL for {}", self.name);
        let path = file.path.as_deref().ok_or_else(invalid)?;
        let (group, coordinate) = self.name.split_once(':').ok_or_else(invalid)?;
        let mut parts = coordinate.split(':');
        let (Some(module), Some(version), _, None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(invalid());
        };
        let group = group.replace('.', "/");
        let filename = coordinate.replace(':', "-");
        if path.split('/').any(|part| {
            matches!(part, "" | "." | "..")
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
        }) || path != format!("{group}/{module}/{version}/{filename}.jar")
            || file.url.strip_prefix("https://libraries.minecraft.net/") != Some(path)
        {
            return Err(invalid());
        }
        let destination = PathBuf::from("libraries").join(path);
        file.artifact(destination)
    }
}

pub fn parse(bytes: &[u8]) -> Result<(Artifact, Vec<Artifact>), String> {
    parse_for(bytes, Platform::new(consts::OS, consts::ARCH)?)
}

fn parse_for(bytes: &[u8], platform: Platform) -> Result<(Artifact, Vec<Artifact>), String> {
    let manifest: Version = serde_json::from_slice(bytes)
        .map_err(|e| format!("Invalid Minecraft {VERSION} manifest: {e}"))?;
    let index = manifest.asset_index;
    let client = manifest.downloads.client;
    if manifest.id != VERSION
        || manifest.main_class != "net.minecraft.client.main.Main"
        || manifest.java_version.major_version != 25
        || manifest.java_version.component != "java-runtime-epsilon"
        || index.id.as_deref() != Some(INDEX)
        || index.url != format!("{META}/{}/{INDEX}.json", index.sha1)
        || client.url
            != format!(
                "https://piston-data.mojang.com/v1/objects/{}/client.jar",
                client.sha1
            )
    {
        return Err(format!("Unexpected Minecraft {VERSION} metadata"));
    }
    let index = index.artifact(format!("assets/indexes/{INDEX}.json").into())?;
    let mut classpath = Vec::with_capacity(manifest.libraries.len() + 1);
    for library in manifest.libraries {
        if platform.allows(&library) {
            classpath.push(library.artifact()?);
        }
    }
    classpath.push(client.artifact(format!("versions/{VERSION}/{VERSION}.jar").into())?);
    Ok((index, classpath))
}

#[derive(Deserialize)]
struct AssetIndex {
    #[serde(deserialize_with = "objects")]
    objects: BTreeMap<String, u64>,
}

#[derive(Deserialize)]
struct Object {
    hash: String,
    size: u64,
}

// Logical asset names are not cache paths. Skip them and deduplicate while decoding.
fn objects<'de, D: Deserializer<'de>>(decoder: D) -> Result<BTreeMap<String, u64>, D::Error> {
    struct Objects;

    impl<'de> de::Visitor<'de> for Objects {
        type Value = BTreeMap<String, u64>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an asset object map")
        }

        fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut objects = BTreeMap::new();
            while let Some((_, mut object)) = map.next_entry::<de::IgnoredAny, Object>()? {
                if !valid_hash(&object.hash) {
                    return Err(de::Error::custom("Invalid asset hash"));
                }
                object.hash.make_ascii_lowercase();
                if let Some(size) = objects.insert(object.hash, object.size)
                    && size != object.size
                {
                    return Err(de::Error::custom("Conflicting sizes for one asset"));
                }
            }
            Ok(objects)
        }
    }

    decoder.deserialize_map(Objects)
}

pub fn assets(bytes: &[u8]) -> Result<Vec<Artifact>, String> {
    let index: AssetIndex = serde_json::from_slice(bytes)
        .map_err(|e| format!("Invalid Minecraft asset index {INDEX}: {e}"))?;
    Ok(index
        .objects
        .into_iter()
        .map(|(sha1, size)| {
            let prefix = &sha1[..2];
            Artifact {
                path: format!("assets/objects/{prefix}/{sha1}").into(),
                url: format!("https://resources.download.minecraft.net/{prefix}/{sha1}"),
                size,
                sha1,
            }
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;

    const HASH: &str = "a80cfcb2fca46b1ed85b797f2b1ab0bbe89c2ba0";

    fn library(name: &str, path: &str) -> serde_json::Value {
        json!({"name": name, "downloads": {"artifact": {
            "path": path, "url": format!("https://libraries.minecraft.net/{path}"),
            "sha1": HASH, "size": 911015
        }}})
    }

    #[test]
    fn selects_only_matching_native_classifiers() {
        let classifiers = [
            "natives-macos-arm64",
            "osx-aarch_64",
            "natives-macos",
            "osx-x86_64",
            "natives-windows",
            "natives-windows-arm64",
            "natives-linux",
            "linux-x86_64",
            "linux-aarch_64",
        ];
        for (os, arch, expected) in [
            ("macos", "aarch64", &classifiers[0..2]),
            ("macos", "x86_64", &classifiers[2..4]),
            ("windows", "x86_64", &classifiers[4..5]),
            ("windows", "aarch64", &classifiers[5..6]),
            ("linux", "x86_64", &classifiers[6..8]),
        ] {
            let platform = Platform::new(os, arch).unwrap();
            for classifier in classifiers {
                let lib = library(&format!("g:m:1:{classifier}"), "m.jar");
                assert_eq!(
                    platform.allows(&serde_json::from_value(lib).unwrap()),
                    expected.contains(&classifier),
                    "{os}/{arch}: {classifier}"
                );
            }
        }
        assert!(Platform::new("linux", "aarch64").is_err());
        assert!(Platform::new("freebsd", "x86_64").is_err());
    }

    #[test]
    fn last_matching_rule_wins_and_no_match_excludes() {
        let mut lib = library("ca.weblite:java-objc-bridge:1.1", "bridge.jar");
        lib["rules"] = json!([
            {"action": "allow", "os": {"name": "osx"}},
            {"action": "disallow", "os": {"arch": "amd64"}}
        ]);
        let lib = serde_json::from_value(lib).unwrap();
        assert!(Platform::new("macos", "aarch64").unwrap().allows(&lib));
        assert!(!Platform::new("macos", "x86_64").unwrap().allows(&lib));
        assert!(!Platform::new("windows", "aarch64").unwrap().allows(&lib));
    }

    #[test]
    fn classpath_preserves_order_and_ends_with_the_client() {
        let mut manifest = json!({
            "id": "26.4.1", "mainClass": "net.minecraft.client.main.Main",
            "javaVersion": {"majorVersion": 25, "component": "java-runtime-epsilon"},
            "assetIndex": {"id": "36", "sha1": HASH, "size": 12,
                "url": format!("{META}/{HASH}/36.json")},
            "downloads": {"client": {"sha1": HASH, "size": 34,
                "url": format!("https://piston-data.mojang.com/v1/objects/{HASH}/client.jar")}},
            "libraries": [library("g:z:1", "g/z/1/z-1.jar"), library("g:a:2", "g/a/2/a-2.jar")]
        });
        let parse_manifest = |value: &serde_json::Value| {
            parse_for(
                &serde_json::to_vec(value).unwrap(),
                Platform::new("macos", "aarch64").unwrap(),
            )
        };
        let (index, cp) = parse_manifest(&manifest).unwrap();
        assert_eq!(index.path, Path::new("assets/indexes/36.json"));
        assert_eq!(cp.len(), 3);
        assert_eq!(cp[0].path, Path::new("libraries/g/z/1/z-1.jar"));
        assert_eq!(cp[1].path, Path::new("libraries/g/a/2/a-2.jar"));
        assert_eq!(cp[2].path, Path::new("versions/26.4.1/26.4.1.jar"));
        assert_eq!(cp[2].size, 34);
        manifest["libraries"][0] = library("g:..:1", "g/../1/..-1.jar");
        assert!(parse_manifest(&manifest).is_err());
    }

    #[test]
    fn assets_use_hashes_not_names_and_reject_conflicts() {
        let mut index = json!({"objects": {
            "../alias": {"hash": HASH, "size": 7},
            "sound": {"hash": HASH.to_uppercase(), "size": 7}
        }});
        let files = assets(&serde_json::to_vec(&index).unwrap()).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(
            files[0].path,
            PathBuf::from(format!("assets/objects/a8/{HASH}"))
        );
        assert_eq!(
            files[0].url,
            format!("https://resources.download.minecraft.net/a8/{HASH}")
        );
        index["objects"]["sound"]["size"] = json!(8);
        assert!(assets(&serde_json::to_vec(&index).unwrap()).is_err());
        index["objects"]["sound"]["hash"] = json!("../");
        assert!(assets(&serde_json::to_vec(&index).unwrap()).is_err());
    }
}
