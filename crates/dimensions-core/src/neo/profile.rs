use super::MAVEN;
use crate::download::Artifact;
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    io::{Read, Seek},
    path::Path,
};
use zip::ZipArchive;

const INVALID: &str = "Unsupported NeoForge client profile";
const MAX_PROFILE: u64 = 1024 * 1024;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Version {
    id: String,
    inherits_from: String,
    main_class: String,
    arguments: Arguments,
    libraries: Vec<Library>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
    game: Vec<String>,
    jvm: Vec<String>,
}

#[derive(Deserialize)]
struct Install {
    spec: u32,
    profile: String,
    version: String,
    minecraft: String,
    json: String,
    data: serde_json::Value,
    processors: Vec<Processor>,
    libraries: Vec<Library>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Processor {
    sides: Option<Vec<String>>,
    jar: String,
    classpath: Vec<String>,
    args: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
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

impl Library {
    fn file(self) -> Result<Artifact, String> {
        let file = self.downloads.artifact;
        let invalid = || format!("Invalid NeoForge library: {}", self.name);
        if self.name.contains('/') || self.name.split(':').any(str::is_empty) {
            return Err(invalid());
        }
        let (group, coordinate) = self.name.split_once(':').ok_or_else(invalid)?;
        let mut parts = coordinate.split(':');
        let (Some(module), Some(version), _, None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(invalid());
        };
        let path = &file.path;
        if path.split('/').any(|part| {
            part.is_empty()
                || part.ends_with('.')
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
        }) || *path
            != format!(
                "{}/{module}/{version}/{}.jar",
                group.replace('.', "/"),
                coordinate.replace(':', "-")
            )
            || !(file.url.strip_prefix(MAVEN) == Some(path.as_str())
                || file.url.strip_prefix("https://libraries.minecraft.net/") == Some(path.as_str()))
            || file.size == 0
        {
            return Err(invalid());
        }
        Ok(Artifact {
            path: Path::new("libraries").join(path),
            url: file.url,
            size: file.size,
            sha1: file.sha1,
        })
    }
}

fn parse<T: DeserializeOwned>(
    jar: &mut ZipArchive<impl Read + Seek>,
    name: &str,
) -> Result<T, String> {
    let entry = jar.by_name(name).map_err(|e| e.to_string())?;
    if !entry.is_file() || entry.size() > MAX_PROFILE {
        return Err(INVALID.into());
    }
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry
        .take(MAX_PROFILE + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX_PROFILE {
        return Err(INVALID.into());
    }
    serde_json::from_slice(&bytes).map_err(|e| format!("Invalid NeoForge {name}: {e}"))
}

// The launcher supplies fixed JVM/game arguments and runs one isolated client task.
// Check that they implement the selected installer, never execute instructions from JSON.
pub(super) fn plan(
    jar: &mut ZipArchive<impl Read + Seek>,
    game: &str,
    version: &str,
) -> Result<(Vec<Artifact>, Artifact, Artifact), String> {
    let launch: Version = parse(jar, "version.json")?;
    let mut install: Install = parse(jar, "install_profile.json")?;
    if launch.id != format!("neoforge-{version}")
        || launch.inherits_from != game
        || launch.main_class != "net.neoforged.fml.startup.Client"
        || launch.arguments.game
            != [
                "--fml.neoForgeVersion",
                version,
                "--fml.mcVersion",
                game,
                "--fml.neoFormVersion",
                "1",
            ]
        || launch.arguments.jvm
            != [
                "-Djava.net.preferIPv6Addresses=system",
                "-DlibraryDirectory=${library_directory}",
                "--add-opens",
                "java.base/java.lang.invoke=ALL-UNNAMED",
                "--add-exports",
                "jdk.naming.dns/com.sun.jndi.dns=java.naming",
            ]
        || !launch
            .libraries
            .iter()
            .any(|lib| lib.name.starts_with("net.neoforged.fancymodloader:loader:"))
        || install.spec != 1
        || install.profile != "NeoForge"
        || install.version != launch.id
        || install.minecraft != game
        || install.json != "/version.json"
        || install.data["MCP_VERSION"]["client"] != format!("'{game}-1'")
        || install.data["PATCHED"]["client"]
            != format!("[net.neoforged:minecraft-client-patched:{version}]")
        || install.data["BINPATCH"]["client"] != "/data/client.lzma"
        || jar.index_for_name("data/client.lzma").is_none()
    {
        return Err(INVALID.into());
    }
    let mut client = install
        .processors
        .iter()
        .filter(|p| !p.sides.as_ref().is_some_and(|s| s == &["server"]));
    let task = client.next().ok_or(INVALID)?;
    let tool_hash = match task.jar.as_str() {
        "net.neoforged.installertools:installertools:4.0.12:fatjar" => {
            "94b6e47c3f51f8ca40f8c54720369a952b821e95"
        }
        "net.neoforged.installertools:installertools:4.0.17:fatjar" => {
            "d0e22dfef7eb7eeffa20fee4c393b3f7cad0323b"
        }
        _ => return Err(INVALID.into()),
    };
    if client.next().is_some()
        || task.sides.as_ref().is_some_and(|s| s != &["client"])
        || task.classpath != [task.jar.as_str()]
        || task.args
            != [
                "--task",
                "PROCESS_MINECRAFT_JAR",
                "--no-mod-manifest",
                "--input",
                "{MINECRAFT_JAR}",
                "--output",
                "{PATCHED}",
                "--extract-libraries-to",
                "{ROOT}/libraries/",
                "--apply-patches",
                "{BINPATCH}",
            ]
    {
        return Err(INVALID.into());
    }
    let files = launch
        .libraries
        .into_iter()
        .map(Library::file)
        .collect::<Result<_, _>>()?;
    let mut take = |name: &str| {
        let i = install
            .libraries
            .iter()
            .position(|l| l.name == name)
            .ok_or_else(|| format!("Missing NeoForge library: {name}"))?;
        let lib = install.libraries.swap_remove(i);
        if !lib.downloads.artifact.url.starts_with(MAVEN) {
            return Err(INVALID.into());
        }
        lib.file()
    };
    let universal = take(&format!("net.neoforged:neoforge:{version}:universal"))?;
    let tool = take(&task.jar)?;
    if tool.sha1 != tool_hash {
        return Err(INVALID.into());
    }
    Ok((files, universal, tool))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::io::{Cursor, Write};
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn library(name: &str, path: &str, sha1: &str) -> Value {
        json!({"name":name,"downloads":{"artifact":{
            "path":path,"url":format!("{MAVEN}{path}"),"size":1,"sha1":sha1
        }}})
    }

    fn profiles() -> (Value, Value) {
        let tool = "net.neoforged.installertools:installertools:4.0.17:fatjar";
        let launch = json!({
            "id":"neoforge-26.3.0.118", "inheritsFrom":"26.3", "mainClass":"net.neoforged.fml.startup.Client",
            "arguments":{
                "game":["--fml.neoForgeVersion","26.3.0.118","--fml.mcVersion","26.3","--fml.neoFormVersion","1"],
                "jvm":["-Djava.net.preferIPv6Addresses=system","-DlibraryDirectory=${library_directory}",
                    "--add-opens","java.base/java.lang.invoke=ALL-UNNAMED",
                    "--add-exports","jdk.naming.dns/com.sun.jndi.dns=java.naming"]
            },
            "libraries":[library("net.neoforged.fancymodloader:loader:12.0.17",
                "net/neoforged/fancymodloader/loader/12.0.17/loader-12.0.17.jar",
                "839a0248253c0799f3816070abf5e2949383b45a")]
        });
        let install = json!({
            "spec":1, "profile":"NeoForge", "version":"neoforge-26.3.0.118", "minecraft":"26.3", "json":"/version.json",
            "data":{
                "MCP_VERSION":{"client":"'26.3-1'"}, "BINPATCH":{"client":"/data/client.lzma"},
                "PATCHED":{"client":"[net.neoforged:minecraft-client-patched:26.3.0.118]"}
            },
            "processors":[
                {"sides":["server"], "jar":tool,"classpath":[tool],"args":["--task","EXTRACT_FILES"]},
                {"jar":tool,"classpath":[tool],"args":["--task","PROCESS_MINECRAFT_JAR","--no-mod-manifest",
                    "--input","{MINECRAFT_JAR}","--output","{PATCHED}","--extract-libraries-to","{ROOT}/libraries/",
                    "--apply-patches","{BINPATCH}"]}
            ],
            "libraries":[library(tool, "net/neoforged/installertools/installertools/4.0.17/installertools-4.0.17-fatjar.jar",
                "d0e22dfef7eb7eeffa20fee4c393b3f7cad0323b"),
                library("net.neoforged:neoforge:26.3.0.118:universal", "net/neoforged/neoforge/26.3.0.118/neoforge-26.3.0.118-universal.jar",
                    "0000000000000000000000000000000000000000")]
        });
        (launch, install)
    }

    fn archive(launch: &Value, install: &Value) -> ZipArchive<Cursor<Vec<u8>>> {
        let mut jar = ZipWriter::new(Cursor::new(Vec::new()));
        for (name, profile) in [("version.json", launch), ("install_profile.json", install)] {
            jar.start_file(name, SimpleFileOptions::default()).unwrap();
            serde_json::to_writer(&mut jar, profile).unwrap();
        }
        jar.start_file("data/client.lzma", SimpleFileOptions::default())
            .unwrap();
        jar.write_all(b"patch").unwrap();
        ZipArchive::new(jar.finish().unwrap()).unwrap()
    }

    #[test]
    fn selected_universal_and_processor_are_separate_from_the_client_classpath() {
        let (launch, install) = profiles();
        let mut jar = archive(&launch, &install);
        let (files, universal, tool) = plan(&mut jar, "26.3", "26.3.0.118").unwrap();
        assert_eq!(files.len(), 1);
        assert!(files[0].path.ends_with("loader-12.0.17.jar"));
        assert!(
            universal
                .path
                .ends_with("26.3.0.118/neoforge-26.3.0.118-universal.jar")
        );
        assert!(tool.path.ends_with("installertools-4.0.17-fatjar.jar"));
        assert!(plan(&mut jar, "26.3", super::super::VERSION).is_err());
        assert!(plan(&mut jar, "26.4.1", "26.3.0.118").is_err());
    }

    #[test]
    fn incompatible_launch_patch_or_maven_instructions_are_rejected() {
        for (in_launch, pointer, value) in [
            (
                true,
                "/mainClass",
                json!("net.minecraftforge.bootstrap.ForgeBootstrap"),
            ),
            (true, "/arguments/game/5", json!("2")),
            (true, "/arguments/jvm/0", json!("-javaagent:other.jar")),
            (
                true,
                "/libraries/0/downloads/artifact/path",
                json!("../other.jar"),
            ),
            (false, "/minecraft", json!("26.4.1")),
            (false, "/data/BINPATCH/client", json!("/data/server.lzma")),
            (
                false,
                "/data/PATCHED/client",
                json!("[net.neoforged:minecraft-client-patched:26.3.0.119]"),
            ),
            (false, "/processors/0/sides", json!(["client"])),
            (false, "/processors/1/args/1", json!("EXTRACT_FILES")),
            (
                false,
                "/libraries/0/downloads/artifact/sha1",
                json!("0000000000000000000000000000000000000000"),
            ),
            (
                false,
                "/libraries/1/downloads/artifact/url",
                json!("https://maven.neoforged.net/releases/unrelated.jar"),
            ),
        ] {
            let (mut launch, mut install) = profiles();
            let profile = if in_launch { &mut launch } else { &mut install };
            *profile.pointer_mut(pointer).unwrap() = value;
            assert!(
                plan(&mut archive(&launch, &install), "26.3", "26.3.0.118").is_err(),
                "{pointer}"
            );
        }
    }
}
