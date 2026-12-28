use super::{GAME, INVALID, MAVEN, launch, patch};
use crate::download::Artifact;
use serde::{Deserialize, de::DeserializeOwned};
use std::{
    collections::HashMap,
    io::{Read, Seek},
    path::{Path, PathBuf},
};
use zip::ZipArchive;

const LIMIT: u64 = 1024 * 1024;
const CONFIG: &str = "de.oceanlabs.mcp:mcp_config:1.20.1-20230612.114412@zip";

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
    minecraft: String,
    version: String,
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
    outputs: Option<HashMap<String, String>>,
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
    sha1: String,
    size: u64,
}

impl Library {
    fn file(self) -> Result<Artifact, String> {
        let maven = self.downloads.artifact;
        let (name, ext) = if self.name == CONFIG {
            (self.name.strip_suffix("@zip").unwrap(), "zip")
        } else {
            (self.name.as_str(), "jar")
        };
        let (group, coordinate) = name.split_once(':').ok_or(INVALID)?;
        let mut parts = coordinate.split(':');
        let (Some(module), Some(version), _, None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            return Err(INVALID.into());
        };
        let path = &maven.path;
        if name.contains('/')
            || name.split(':').any(str::is_empty)
            || path.split('/').any(|part| {
                part.is_empty()
                    || part.ends_with('.')
                    || !part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
            })
            || *path
                != format!(
                    "{}/{module}/{version}/{}.{ext}",
                    group.replace('.', "/"),
                    coordinate.replace(':', "-")
                )
            || !(maven.url.strip_prefix(MAVEN) == Some(path.as_str())
                || maven.url.strip_prefix("https://libraries.minecraft.net/")
                    == Some(path.as_str()))
            || !(1..=64 * 1024 * 1024).contains(&maven.size)
        {
            return Err(format!("Invalid Forge library: {}", self.name));
        }
        Ok(Artifact {
            path: Path::new("libraries").join(path),
            url: maven.url,
            size: maven.size,
            sha1: maven.sha1,
        })
    }
}

fn parse<T: DeserializeOwned>(
    jar: &mut ZipArchive<impl Read + Seek>,
    name: &str,
) -> Result<T, String> {
    let entry = jar.by_name(name).map_err(|e| e.to_string())?;
    if !entry.is_file() || entry.size() > LIMIT {
        return Err(INVALID.into());
    }
    let mut bytes = Vec::with_capacity(entry.size() as usize);
    entry
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() as u64 > LIMIT {
        return Err(INVALID.into());
    }
    serde_json::from_slice(&bytes).map_err(|e| format!("Invalid Forge {name}: {e}"))
}

pub(super) struct Plan {
    pub files: Vec<Artifact>,
    pub runtime: usize,
    pub classpaths: Vec<Vec<usize>>,
    pub config: usize,
    pub patched: PathBuf,
    pub patched_sha: String,
}

fn classpaths(
    processors: &[Processor],
    indices: &HashMap<&str, usize>,
) -> Result<Vec<Vec<usize>>, String> {
    let mut client = processors
        .iter()
        .filter(|p| !p.sides.as_ref().is_some_and(|s| s == &["server"]));
    let mut result = Vec::with_capacity(patch::STEPS.len());
    for (tool, args) in patch::STEPS {
        let task = client.next().ok_or(INVALID)?;
        if !tool.accepts(&task.jar)
            || task.args != args
            || task.sides.as_ref().is_some_and(|s| s != &["client"])
            || !tool.outputs(task.outputs.as_ref())
        {
            return Err(INVALID.into());
        }
        let paths = std::iter::once(&task.jar)
            .chain(&task.classpath)
            .map(|name| indices.get(name.as_str()).copied().ok_or(INVALID))
            .collect::<Result<Vec<_>, _>>()?;
        result.push(paths);
    }
    if client.next().is_some() {
        return Err(INVALID.into());
    }
    Ok(result)
}

pub(super) fn plan(jar: &mut ZipArchive<impl Read + Seek>, version: &str) -> Result<Plan, String> {
    let launch: Version = parse(jar, "version.json")?;
    let install: Install = parse(jar, "install_profile.json")?;
    let data = &install.data;
    let loader = format!("net.minecraftforge:fmlloader:{version}");
    if launch.id != format!("{GAME}-forge-{}", launch::build(version))
        || launch.inherits_from != GAME
        || launch.main_class != launch::MAIN
        || launch.arguments.game != launch::game(version)
        || !launch.libraries.iter().any(|l| l.name == loader)
        || install.spec != 1
        || install.profile != "forge"
        || install.minecraft != GAME
        || install.version != launch.id
        || install.json != "/version.json"
        || data["MCP_VERSION"]["client"] != "'20230612.114412'"
        || data["BINPATCH"]["client"] != "/data/client.lzma"
        || data["PATCHED"]["client"] != format!("[net.minecraftforge:forge:{version}:client]")
        || data["MC_SLIM_SHA"]["client"] != format!("'{}'", patch::SLIM_SHA)
        || data["MC_EXTRA_SHA"]["client"] != format!("'{}'", patch::EXTRA_SHA)
        || jar.index_for_name("data/client.lzma").is_none()
    {
        return Err(INVALID.into());
    }
    let patched_sha = data["PATCHED_SHA"]["client"]
        .as_str()
        .and_then(|s| s.strip_prefix('\''))
        .and_then(|s| s.strip_suffix('\''))
        .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or(INVALID)?;
    let runtime = launch.libraries.len();
    let indices: HashMap<_, _> = install
        .libraries
        .iter()
        .enumerate()
        .map(|(i, l)| (l.name.as_str(), runtime + i))
        .collect();
    if indices.len() != install.libraries.len()
        || [
            "forge",
            "fmlcore",
            "javafmllanguage",
            "lowcodelanguage",
            "mclanguage",
        ]
        .iter()
        .any(|name| {
            let classifier = if *name == "forge" { ":universal" } else { "" };
            !indices
                .contains_key(format!("net.minecraftforge:{name}:{version}{classifier}").as_str())
        })
    {
        return Err(INVALID.into());
    }
    let config = *indices.get(CONFIG).ok_or(INVALID)?;
    let classpaths = classpaths(&install.processors, &indices)?;
    let mut files = Vec::with_capacity(runtime + install.libraries.len() + 1);
    for lib in launch.libraries.into_iter().chain(install.libraries) {
        files.push(lib.file()?);
    }
    launch::validate(&launch.arguments.jvm, &files[..runtime])?;
    // Replace the installer's DOWNLOAD_MOJMAPS task with Mojang's verified 1.20.1 download.
    files.push(Artifact {
        path: patch::MOJMAPS.into(),
        url: "https://piston-data.mojang.com/v1/objects/6c48521eed01fe2e8ecdadbd5ae348415f3c47da/client.txt".into(),
        sha1: "6c48521eed01fe2e8ecdadbd5ae348415f3c47da".into(),
        size: 8_001_795,
    });
    Ok(Plan {
        files,
        runtime,
        classpaths,
        config,
        patched: format!("libraries/net/minecraftforge/forge/{version}/forge-{version}-client.jar")
            .into(),
        patched_sha: patched_sha.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn processor_arguments_cannot_extend_or_redirect_the_client_recipe() {
        let tools = "net.minecraftforge:installertools:1.4.1";
        let jars = [
            tools,
            tools,
            tools,
            "net.minecraftforge:jarsplitter:1.1.4",
            "net.minecraftforge:ForgeAutoRenamingTool:0.1.22:all",
            "net.minecraftforge:binarypatcher:1.1.1",
        ];
        let indices = jars
            .iter()
            .enumerate()
            .map(|(i, &name)| (name, i))
            .collect();
        let mut tasks: Vec<_> = jars
            .into_iter()
            .zip(patch::STEPS)
            .map(|(jar, (tool, args))| Processor {
                sides: None,
                jar: jar.into(),
                classpath: Vec::new(),
                args: args.iter().map(|s| s.to_string()).collect(),
                outputs: (tool == patch::Tool::Split).then(|| {
                    HashMap::from([
                        ("{MC_EXTRA}".into(), "{MC_EXTRA_SHA}".into()),
                        ("{MC_SLIM}".into(), "{MC_SLIM_SHA}".into()),
                    ])
                }),
            })
            .collect();
        assert_eq!(classpaths(&tasks, &indices).unwrap()[5], [5]);
        tasks[2].args.push("--extra".into());
        assert!(classpaths(&tasks, &indices).is_err());
        tasks[2].args.pop();
        tasks[4].classpath.push("other:tool:1".into());
        assert!(classpaths(&tasks, &indices).is_err());
        tasks[4].classpath.clear();
        tasks[5].jar = tools.into();
        assert!(classpaths(&tasks, &indices).is_err());
        tasks.pop();
        assert!(classpaths(&tasks, &indices).is_err());
    }

    #[test]
    fn maven_artifacts_cannot_cross_origins_or_overwrite_another_coordinate() {
        let library = |name: &str, path: &str, url: &str| {
            serde_json::from_value::<Library>(json!({
                "name": name, "downloads":{"artifact":{
                    "path":path,"url":url,"size":30,"sha1":"0".repeat(40)
                }}
            }))
            .unwrap()
            .file()
        };
        let path = "net/minecraftforge/forge/1/forge-1.jar";
        let url = format!("{MAVEN}{path}");
        let name = "net.minecraftforge:forge:1";
        assert!(library(name, path, &format!("https://example.org/{path}")).is_err());
        assert!(library(name, path, &format!("{url}?other")).is_err());
        assert!(library("net.minecraftforge:other:1", path, &url).is_err());
        let traversal = "net/../forge/1/forge-1.jar";
        assert!(library("net...:forge:1", traversal, &format!("{MAVEN}{traversal}")).is_err());
    }
}
