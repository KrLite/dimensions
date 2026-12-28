use super::profile::Plan;
use crate::{
    download::Artifact,
    manifest::cache,
    neo_patch::{Job, java_command},
};
use sha1::{Digest, Sha1};
use std::{
    collections::HashMap,
    env, fs,
    io::{self, Read, Seek},
    path::{self, Path},
    sync::atomic::AtomicBool,
};
use zip::ZipArchive;

pub(super) const MOJMAPS: &str = "libraries/net/minecraft/client/1.20.1-20230612.114412/client-1.20.1-20230612.114412-mappings.txt";
const EXTRA: &str =
    "libraries/net/minecraft/client/1.20.1-20230612.114412/client-1.20.1-20230612.114412-extra.jar";
pub(super) const SLIM_SHA: &str = "de86b035d2da0f78940796bb95c39a932ed84834";
pub(super) const EXTRA_SHA: &str = "8c5a95cbce940cfdb304376ae9fea47968d02587";
const MCP: &str = "[de.oceanlabs.mcp:mcp_config:1.20.1-20230612.114412@zip]";

#[derive(Clone, Copy, PartialEq)]
pub(super) enum Tool {
    Mappings,
    Download,
    Merge,
    Split,
    Rename,
    Patch,
}

impl Tool {
    pub(super) fn accepts(self, jar: &str) -> bool {
        match self {
            Self::Mappings | Self::Download | Self::Merge => matches!(
                jar,
                "net.minecraftforge:installertools:1.3.0"
                    | "net.minecraftforge:installertools:1.4.1"
            ),
            Self::Split => jar == "net.minecraftforge:jarsplitter:1.1.4",
            Self::Rename => jar == "net.minecraftforge:ForgeAutoRenamingTool:0.1.22:all",
            Self::Patch => jar == "net.minecraftforge:binarypatcher:1.1.1",
        }
    }

    pub(super) fn outputs(self, outputs: Option<&HashMap<String, String>>) -> bool {
        if self == Self::Split {
            outputs.is_some_and(|map| {
                map.len() == 2
                    && map.get("{MC_SLIM}").map(String::as_str) == Some("{MC_SLIM_SHA}")
                    && map.get("{MC_EXTRA}").map(String::as_str) == Some("{MC_EXTRA_SHA}")
            })
        } else {
            outputs.is_none()
        }
    }

    fn main(self) -> &'static str {
        match self {
            Self::Mappings | Self::Merge => "net.minecraftforge.installertools.ConsoleTool",
            Self::Download => unreachable!(),
            Self::Split => "net.minecraftforge.jarsplitter.ConsoleTool",
            Self::Rename => "net.minecraftforge.fart.Main",
            Self::Patch => "net.minecraftforge.binarypatcher.ConsoleTool",
        }
    }
}

// This is the complete client recipe. Only these literals reach Java, never
// options, class names, output paths or server tasks supplied by an installer.
pub(super) const STEPS: [(Tool, &[&str]); 6] = [
    (
        Tool::Mappings,
        &[
            "--task",
            "MCP_DATA",
            "--input",
            MCP,
            "--output",
            "{MAPPINGS}",
            "--key",
            "mappings",
        ],
    ),
    (
        Tool::Download,
        &[
            "--task",
            "DOWNLOAD_MOJMAPS",
            "--version",
            "1.20.1",
            "--side",
            "{SIDE}",
            "--output",
            "{MOJMAPS}",
        ],
    ),
    (
        Tool::Merge,
        &[
            "--task",
            "MERGE_MAPPING",
            "--left",
            "{MAPPINGS}",
            "--right",
            "{MOJMAPS}",
            "--output",
            "{MERGED_MAPPINGS}",
            "--classes",
            "--reverse-right",
        ],
    ),
    (
        Tool::Split,
        &[
            "--input",
            "{MINECRAFT_JAR}",
            "--slim",
            "{MC_SLIM}",
            "--extra",
            "{MC_EXTRA}",
            "--srg",
            "{MERGED_MAPPINGS}",
        ],
    ),
    (
        Tool::Rename,
        &[
            "--input",
            "{MC_SLIM}",
            "--output",
            "{MC_SRG}",
            "--names",
            "{MERGED_MAPPINGS}",
            "--ann-fix",
            "--ids-fix",
            "--src-fix",
            "--record-fix",
        ],
    ),
    (
        Tool::Patch,
        &[
            "--clean",
            "{MC_SRG}",
            "--output",
            "{PATCHED}",
            "--apply",
            "{BINPATCH}",
        ],
    ),
];

fn verified(job: &Job<'_>, file: fs::File, expected: &str) -> io::Result<bool> {
    const LIMIT: u64 = 128 * 1024 * 1024;
    let mut sha = Sha1::new();
    let size = job.copy(file.take(LIMIT + 1), &mut sha)?;
    Ok(size <= LIMIT && format!("{:x}", sha.finalize()) == expected)
}

pub(super) fn apply(
    root: &Path,
    java: &Path,
    installer: &mut ZipArchive<impl Read + Seek>,
    plan: &Plan,
    client: &Artifact,
    cancel: &AtomicBool,
) -> io::Result<()> {
    let job = Job::new(cancel);
    job.check()?;
    let root = path::absolute(root)?;
    let extra = cache::checked_path(&root, Path::new(EXTRA), true)?;
    // All 47.x builds use the same split of the vanilla client.
    let _guard = job.lock(&extra.with_extension("jar.lock"))?;
    let patched = cache::checked_path(&root, &plan.patched, true)?;
    let cached = |path: &Path, sha: &str| -> io::Result<bool> {
        match cache::open(&root, path, None)? {
            Some(file) => verified(&job, file, sha),
            None => Ok(false),
        }
    };
    if cached(Path::new(EXTRA), EXTRA_SHA)? && cached(&plan.patched, &plan.patched_sha)? {
        return Ok(());
    }

    let temp = tempfile::tempdir_in(extra.parent().unwrap())?;
    let work = temp.path();
    let patch = work.join("client.lzma");
    job.extract(installer, &patch)?;
    let mappings = work.join("mappings.txt");
    let merged = work.join("merged.txt");
    let slim = work.join("slim.jar");
    let resources = work.join("extra.jar");
    let srg = work.join("srg.jar");
    let output = work.join("client.jar");
    let config = root.join(&plan.files[plan.config].path);
    let mojmaps = root.join(MOJMAPS);
    let client = root.join(&client.path);
    for ((tool, args), indices) in STEPS.into_iter().zip(&plan.classpaths) {
        if tool == Tool::Download {
            continue;
        }
        let classpath = env::join_paths(indices.iter().map(|&i| root.join(&plan.files[i].path)))
            .map_err(io::Error::other)?;
        let mut cmd = java_command(java, work)?;
        cmd.args([
            "-Djava.awt.headless=true",
            "-Duser.timezone=UTC",
            "-Xmx1G",
            "-cp",
        ])
        .arg(classpath)
        .arg(tool.main());
        for &arg in args {
            cmd.arg(match arg {
                MCP => config.as_os_str(),
                "{MINECRAFT_JAR}" => client.as_os_str(),
                "{MAPPINGS}" => mappings.as_os_str(),
                "{MOJMAPS}" => mojmaps.as_os_str(),
                "{MERGED_MAPPINGS}" => merged.as_os_str(),
                "{MC_SLIM}" => slim.as_os_str(),
                "{MC_EXTRA}" => resources.as_os_str(),
                "{MC_SRG}" => srg.as_os_str(),
                "{PATCHED}" => output.as_os_str(),
                "{BINPATCH}" => patch.as_os_str(),
                flag => std::ffi::OsStr::new(flag),
            });
        }
        job.check()?;
        job.wait(&mut cmd.spawn()?)
            .map_err(|e| io::Error::new(e.kind(), format!("{}: {e}", tool.main())))?;
        if tool == Tool::Split
            && (!verified(&job, fs::File::open(&slim)?, SLIM_SHA)?
                || !verified(&job, fs::File::open(&resources)?, EXTRA_SHA)?)
        {
            return Err(io::Error::other("Forge split client SHA-1 mismatch"));
        }
    }
    if !verified(&job, fs::File::open(&output)?, &plan.patched_sha)? {
        return Err(io::Error::other("Forge patched client SHA-1 mismatch"));
    }
    job.check()?;
    fs::rename(resources, extra)?;
    fs::rename(output, patched)
}
