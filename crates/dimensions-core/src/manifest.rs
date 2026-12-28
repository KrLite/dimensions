use std::{collections::BTreeMap, env::consts, fmt, path::PathBuf};

pub(crate) mod cache;
#[cfg(test)]
mod version_tests;
mod versions;

#[cfg(test)]
pub(crate) use version_tests::test_catalog;
pub use versions::{GameVersion, Release, catalog, java_major, resolve, supported_id};
pub(crate) use versions::{cached_client, resolve_from};

use serde::{Deserialize, Deserializer, de};

use crate::download::Artifact;

const META: &str = "https://piston-meta.mojang.com/v1/packages";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Version {
    id: String,
    #[serde(rename = "type")]
    kind: Option<String>,
    assets: Option<String>,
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
    fn valid(&self) -> bool {
        valid_hash(&self.sha1) && (1..=u32::MAX as u64).contains(&self.size)
    }

    fn artifact(self, path: PathBuf) -> Artifact {
        Artifact {
            path,
            url: self.url,
            size: self.size,
            sha1: self.sha1,
        }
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
        // These releases ship ARM Netty for Linux, but no Linux ARM LWJGL runtime.
        let (os, native, netty) = match (os, arch) {
            ("macos", "aarch64") => ("osx", "natives-macos-arm64", Some("osx-aarch_64")),
            ("macos", "x86_64") => ("osx", "natives-macos", Some("osx-x86_64")),
            ("windows", "aarch64") => ("windows", "natives-windows-arm64", None),
            ("windows", "x86_64") => ("windows", "natives-windows", None),
            ("linux", "x86_64") => ("linux", "natives-linux", Some("linux-x86_64")),
            _ => return Err(format!("Minecraft does not support {os}/{arch}")),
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
            // Some releases use a patched FreeType jar for Intel Macs.
            Some("natives-macos-patch") => self.native == "natives-macos",
            Some(classifier) => classifier == self.native || Some(classifier) == self.netty,
        }
    }
}

impl Library {
    fn validate(&self) -> Result<(), String> {
        let file = &self.downloads.artifact;
        let invalid = || format!("Invalid library metadata for {}", self.name);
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
        if !file.valid()
            || path.split('/').any(|part| {
                part.is_empty()
                    || part.ends_with('.')
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
            })
            || path != format!("{group}/{module}/{version}/{filename}.jar")
            || file.url.strip_prefix("https://libraries.minecraft.net/") != Some(path)
        {
            return Err(invalid());
        }
        Ok(())
    }
}

pub fn parse(id: &str, bytes: &[u8]) -> Result<(Artifact, Vec<Artifact>), String> {
    parse_for(id, bytes, Platform::new(consts::OS, consts::ARCH)?)
}

fn validated(id: &str, bytes: &[u8]) -> Result<Version, String> {
    let (major, kind) =
        versions::target(id).ok_or_else(|| format!("Unsupported Minecraft version: {id}"))?;
    let manifest: Version = serde_json::from_slice(bytes)
        .map_err(|e| format!("Invalid Minecraft {id} manifest: {e}"))?;
    let index = &manifest.asset_index;
    let index_id = index.id.as_deref().unwrap_or_default();
    let client = &manifest.downloads.client;
    if manifest.id != id
        || manifest.kind.as_deref().is_some_and(|value| value != kind)
        || manifest.main_class != "net.minecraft.client.main.Main"
        || manifest.java_version.major_version != major
        || manifest.java_version.component != crate::java::component(major)?
        || !index.valid()
        || !client.valid()
        || index_id.is_empty()
        || !index_id.bytes().all(|b| b.is_ascii_digit())
        || manifest
            .assets
            .as_deref()
            .is_some_and(|value| value != index_id)
        || index.url != format!("{META}/{}/{index_id}.json", index.sha1)
        || client.url
            != format!(
                "https://piston-data.mojang.com/v1/objects/{}/client.jar",
                client.sha1
            )
    {
        return Err(format!("Unexpected Minecraft {id} metadata"));
    }
    for library in &manifest.libraries {
        library.validate()?;
    }
    Ok(manifest)
}

fn version_files(id: &str, bytes: &[u8]) -> Result<(Artifact, Artifact, Vec<Library>), String> {
    let manifest = validated(id, bytes)?;
    let index_id = manifest.asset_index.id.as_deref().unwrap();
    let path = format!("assets/indexes/{index_id}.json").into();
    let index = manifest.asset_index.artifact(path);
    let client = manifest
        .downloads
        .client
        .artifact(format!("versions/{id}/{id}.jar").into());
    Ok((index, client, manifest.libraries))
}

pub(crate) fn panorama_files(id: &str, bytes: &[u8]) -> Result<(Artifact, Artifact), String> {
    version_files(id, bytes).map(|(index, client, _)| (index, client))
}

fn parse_for(
    id: &str,
    bytes: &[u8],
    platform: Platform,
) -> Result<(Artifact, Vec<Artifact>), String> {
    let (index, client, libraries) = version_files(id, bytes)?;
    let mut classpath = Vec::with_capacity(libraries.len() + 1);
    for library in libraries {
        if platform.allows(&library) {
            let file = library.downloads.artifact;
            let path = PathBuf::from("libraries").join(file.path.as_ref().unwrap());
            classpath.push(file.artifact(path));
        }
    }
    classpath.push(client);
    Ok((index, classpath))
}

#[derive(Deserialize)]
struct AssetIndex {
    #[serde(deserialize_with = "objects")]
    objects: BTreeMap<String, u64>,
}

#[derive(Deserialize)]
pub(crate) struct Object {
    #[serde(deserialize_with = "asset_hash")]
    hash: String,
    size: u64,
}

fn asset_hash<'de, D: Deserializer<'de>>(decoder: D) -> Result<String, D::Error> {
    let mut hash = String::deserialize(decoder)?;
    if !valid_hash(&hash) {
        return Err(de::Error::custom("Invalid asset hash"));
    }
    hash.make_ascii_lowercase();
    Ok(hash)
}

impl Object {
    pub(crate) fn artifact(self) -> Artifact {
        let prefix = &self.hash[..2];
        Artifact {
            path: format!("assets/objects/{prefix}/{}", self.hash).into(),
            url: format!(
                "https://resources.download.minecraft.net/{prefix}/{}",
                self.hash
            ),
            size: self.size,
            sha1: self.hash,
        }
    }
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
            while let Some((_, object)) = map.next_entry::<de::IgnoredAny, Object>()? {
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
    let index: AssetIndex =
        serde_json::from_slice(bytes).map_err(|e| format!("Invalid Minecraft asset index: {e}"))?;
    Ok(index
        .objects
        .into_iter()
        .map(|(hash, size)| Object { hash, size }.artifact())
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
            "natives-macos-patch",
            "natives-windows",
            "natives-windows-arm64",
            "natives-linux",
            "linux-x86_64",
            "linux-aarch_64",
        ];
        for (os, arch, expected) in [
            ("macos", "aarch64", &classifiers[0..2]),
            ("macos", "x86_64", &classifiers[2..5]),
            ("windows", "x86_64", &classifiers[5..6]),
            ("windows", "aarch64", &classifiers[6..7]),
            ("linux", "x86_64", &classifiers[7..9]),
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
    fn release_selects_its_own_metadata_client_index_and_runtime() {
        for (id, index, major, component) in [
            ("26.4.1", "36", 25, "java-runtime-epsilon"),
            ("26.1-snapshot-1", "29", 25, "java-runtime-epsilon"),
            ("1.21.11", "29", 21, "java-runtime-delta"),
            ("1.20.5", "16", 21, "java-runtime-delta"),
            ("24w14a", "16", 21, "java-runtime-delta"),
        ] {
            let mut value = json!({
                "id": id, "mainClass": "net.minecraft.client.main.Main",
                "javaVersion": {"majorVersion": major, "component": component},
                "assetIndex": {"id": index, "sha1": HASH, "size": 12,
                    "url": format!("{META}/{HASH}/{index}.json")},
                "downloads": {"client": {"sha1": HASH, "size": 34,
                    "url": format!("https://piston-data.mojang.com/v1/objects/{HASH}/client.jar")}},
                "libraries": []
            });
            let read = |v: &serde_json::Value| {
                parse_for(
                    id,
                    &serde_json::to_vec(v).unwrap(),
                    Platform::new("linux", "x86_64").unwrap(),
                )
            };
            let (assets, cp) = read(&value).unwrap();
            assert_eq!(
                assets.path,
                PathBuf::from(format!("assets/indexes/{index}.json"))
            );
            assert_eq!(cp[0].path, PathBuf::from(format!("versions/{id}/{id}.jar")));
            value["javaVersion"]["majorVersion"] = json!(17);
            assert!(read(&value).is_err());
            value["javaVersion"]["majorVersion"] = json!(major);
            value["javaVersion"]["component"] = json!("java-runtime-gamma");
            assert!(read(&value).is_err());
            value["javaVersion"]["component"] = json!(component);
            value["assetIndex"]["id"] = json!("30");
            assert!(read(&value).is_err());
            value["assetIndex"]["url"] = json!(format!("{META}/{HASH}/30.json"));
            assert_eq!(
                read(&value).unwrap().0.path,
                Path::new("assets/indexes/30.json")
            );
            value["assetIndex"]["id"] = json!("../30");
            value["assetIndex"]["url"] = json!(format!("{META}/{HASH}/../30.json"));
            assert!(read(&value).is_err());
        }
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
                "26.4.1",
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
