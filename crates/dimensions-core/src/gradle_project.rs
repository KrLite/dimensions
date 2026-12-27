use crate::preferences::checked_metadata;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

#[derive(Debug, PartialEq, Eq)]
pub struct Project {
    pub root: PathBuf,
    pub name: String,
    pub environments: Vec<String>,
}

const SETTINGS: [&str; 2] = ["settings.gradle", "settings.gradle.kts"];
const BUILDS: [&str; 2] = ["build.gradle", "build.gradle.kts"];

fn regular(path: &Path) -> io::Result<()> {
    if !checked_metadata(path)?.is_file() {
        return Err(io::Error::other("Expected a regular file"));
    }
    Ok(())
}

fn source(path: &Path) -> io::Result<String> {
    regular(path)?;
    let mut bytes = Vec::new();
    File::open(path)?.take(256 * 1024).read_to_end(&mut bytes)?;
    // A bounded read can end in the middle of a UTF-8 character.
    Ok(String::from_utf8(bytes)
        .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned()))
}

pub fn inspect(root: &Path) -> Result<Project, String> {
    let root = std::path::absolute(root).map_err(|e| e.to_string())?;
    for file in [
        "gradle/wrapper/gradle-wrapper.jar",
        "gradle/wrapper/gradle-wrapper.properties",
    ] {
        regular(&root.join(file)).map_err(|e| format!("{file}: {e}"))?;
    }

    let catalog = source(&root.join("gradle/libs.versions.toml")).unwrap_or_default();
    let aliases = plugin_aliases(&catalog);
    let mut environments = BTreeSet::new();
    let mut name = None;
    let mut found = false;
    for file in SETTINGS.into_iter().chain(BUILDS) {
        let text = match source(&root.join(file)) {
            Ok(text) => text,
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("{file}: {e}")),
        };
        found = true;
        let declared = declarations(&text, &aliases, &mut environments);
        if SETTINGS.contains(&file) && name.is_none() {
            name = declared.map(str::to_owned);
        }
    }
    if !found {
        return Err("Choose a Gradle project with a settings or build script.".into());
    }
    let mut remaining = 1024;
    modules(&root, 0, &mut remaining, &aliases, &mut environments);
    let name = name.unwrap_or_else(|| {
        root.file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    });
    Ok(Project {
        root,
        name,
        environments: environments.into_iter().map(str::to_owned).collect(),
    })
}

// Project directories can be remapped or included dynamically. Never interpret paths
// from settings; bound both traversal and the amount of source read per script.
fn modules(
    dir: &Path,
    depth: usize,
    remaining: &mut usize,
    aliases: &BTreeMap<String, &'static str>,
    environments: &mut BTreeSet<&'static str>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries {
        if *remaining == 0 {
            break;
        }
        *remaining -= 1;
        let Ok(entry) = entry else { continue };
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        let file = entry.file_name();
        let Some(file) = file.to_str() else { continue };
        if depth > 0 && kind.is_file() && BUILDS.contains(&file) {
            if let Ok(text) = source(&entry.path()) {
                declarations(&text, aliases, environments);
            }
        } else if depth < 4
            && kind.is_dir()
            && !file.starts_with('.')
            && !matches!(
                file,
                "build" | "gradle" | "src" | "run" | "out" | "node_modules" | "target"
            )
        {
            let child = entry.path();
            if checked_metadata(&child).is_ok_and(|m| m.is_dir()) {
                modules(&child, depth + 1, remaining, aliases, environments);
            }
        }
    }
}

fn environment(id: &str) -> Option<&'static str> {
    Some(match id {
        "net.neoforged.moddev"
        | "net.neoforged.moddev.legacyforge"
        | "net.neoforged.moddev.repositories" => "NeoForge ModDevGradle",
        "net.neoforged.gradle.userdev"
        | "net.neoforged.gradle.vanilla"
        | "net.neoforged.gradle.neoform"
        | "net.neoforged.gradle.common"
        | "net.neoforged.gradle.platform" => "NeoForge NeoGradle",
        "net.minecraftforge.forgedev" => "ForgeDev",
        "net.minecraftforge.gradle"
        | "net.minecraftforge.gradle.forge"
        | "net.minecraftforge.gradle.patcher"
        | "net.minecraftforge.gradle.mcp"
        | "forge" => "ForgeGradle",
        "fabric-loom" | "net.fabricmc.fabric-loom" | "net.fabricmc.fabric-loom-remap" => {
            "Fabric Loom"
        }
        "dev.architectury.loom" => "Architectury Loom",
        "org.quiltmc.loom" => "Quilt Loom",
        "org.spongepowered.gradle.vanilla" => "VanillaGradle",
        "xyz.wagyourtail.unimined" => "Unimined",
        _ => return None,
    })
}

// Only literal declarations count. Keep quoted text atomic so comments, log
// messages and dependency strings cannot masquerade as plugin applications.
#[derive(Clone)]
struct Tokens<'a>(&'a str);

impl<'a> Iterator for Tokens<'a> {
    type Item = &'a str;

    fn next(&mut self) -> Option<Self::Item> {
        loop {
            let s = self.0.trim_start();
            if s.starts_with("//") || s.starts_with('#') {
                self.0 = s.split_once('\n')?.1;
            } else if let Some(comment) = s.strip_prefix("/*") {
                self.0 = comment.split_once("*/")?.1;
            } else {
                let first = s.chars().next()?;
                let len = if matches!(first, '\'' | '"') {
                    let mut chars = s.char_indices().skip(1);
                    loop {
                        let (i, ch) = chars.next()?;
                        if ch == first {
                            break i + 1;
                        }
                        if ch == '\\' {
                            chars.next()?;
                        }
                    }
                } else {
                    let word = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '.' | '-');
                    if word(first) {
                        s.find(|c| !word(c)).unwrap_or(s.len())
                    } else {
                        first.len_utf8()
                    }
                };
                self.0 = &s[len..];
                return Some(&s[..len]);
            }
        }
    }
}

impl<'a> Tokens<'a> {
    fn argument(&mut self) -> Option<&'a str> {
        let token = self.next()?;
        Some(if token == "(" { self.next()? } else { token })
    }

    fn string(&mut self) -> Option<&'a str> {
        let token = self.argument()?;
        if let Some(value) = token.strip_prefix('\'') {
            return value.strip_suffix('\'');
        }
        let value = token.strip_prefix('"')?.strip_suffix('"')?;
        (!value.contains('$')).then_some(value)
    }
}

fn plugin_aliases(catalog: &str) -> BTreeMap<String, &'static str> {
    let mut aliases = BTreeMap::new();
    let mut plugins = false;
    for line in catalog.lines().map(str::trim) {
        if line.starts_with('[') {
            plugins = line.starts_with("[plugins]");
        } else if plugins && let Some((key, value)) = line.split_once('=') {
            let mut tokens = Tokens(value);
            let id = if value.trim_start().starts_with('{') {
                if !tokens.any(|t| t == "id") || tokens.next() != Some("=") {
                    continue;
                }
                tokens.string()
            } else {
                tokens
                    .string()
                    .and_then(|s| s.split_once(':').map(|(id, _)| id))
            };
            if let Some(label) = id.and_then(environment) {
                aliases.insert(
                    key.trim()
                        .trim_matches(['\'', '"'])
                        .replace(['-', '_'], "."),
                    label,
                );
            }
        }
    }
    aliases
}

fn declarations<'a>(
    text: &'a str,
    aliases: &BTreeMap<String, &'static str>,
    environments: &mut BTreeSet<&'static str>,
) -> Option<&'a str> {
    let mut name = None;
    let mut tokens = Tokens(text);
    while let Some(token) = tokens.next() {
        let mut args = tokens.clone();
        let label = match token {
            "rootProject.name" if args.next() == Some("=") => {
                name = args
                    .string()
                    .map(str::trim)
                    .filter(|s| !s.is_empty() && !s.contains(char::is_control));
                continue;
            }
            "id" => args.string().and_then(environment),
            "apply"
                if args.argument() == Some("plugin") && matches!(args.next(), Some(":" | "=")) =>
            {
                args.string().and_then(environment)
            }
            "alias" => args
                .argument()
                .and_then(|key| aliases.get(key.strip_prefix("libs.plugins.")?).copied()),
            "classpath" => match args
                .string()
                .and_then(|s| s.rsplit_once(':'))
                .map(|(module, _)| module)
            {
                Some("net.minecraftforge.gradle:ForgeGradle") => Some("ForgeGradle"),
                Some("net.fabricmc:fabric-loom") => Some("Fabric Loom"),
                _ => None,
            },
            _ => continue,
        };
        if let Some(label) = label {
            environments.insert(label);
        }
    }
    name
}

pub fn valid_task(task: &str) -> bool {
    task.strip_prefix(':')
        .unwrap_or(task)
        .split(':')
        .all(|part| {
            let mut bytes = part.bytes();
            bytes
                .next()
                .is_some_and(|b| b.is_ascii_alphanumeric() || b == b'_')
                && bytes.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        })
}

fn priority(path: &str) -> u8 {
    match path.rsplit(':').next().unwrap() {
        "runClient" => 0,
        "runServer" => 1,
        "runData" => 2,
        "run" => 3,
        name if name
            .strip_prefix("run")
            .is_some_and(|suffix| suffix.starts_with(|c: char| !c.is_ascii_lowercase())) =>
        {
            3
        }
        "build" => 4,
        "assemble" | "jar" | "remapJar" | "shadowJar" => 5,
        _ => 6,
    }
}

pub fn tasks(stdout: &str) -> Vec<String> {
    let heading = |line: &str| line.ends_with(" tasks") && !line.contains(" - ");
    let grouped = stdout.lines().any(heading);
    let mut listing = !grouped;
    let mut paths = Vec::new();
    for line in stdout.lines().map(str::trim_end) {
        if heading(line) {
            listing = true;
            continue;
        }
        if line == "Rules" || line.starts_with("BUILD ") || (grouped && line.is_empty()) {
            listing = false;
            continue;
        }
        if !listing {
            continue;
        }
        // --all includes tasks without descriptions. Outside a complete report,
        // accept only recognizable rows, not arbitrary single-word log lines.
        let row = line.split_once(" - ");
        let path = row.map_or(line, |(name, _)| name);
        if valid_task(path)
            && (grouped || row.is_some() || path.contains(':') || priority(path) < 6)
        {
            paths.push(path);
        }
    }
    paths.sort_unstable_by_key(|path| (priority(path), path.contains(':'), *path));
    paths.dedup();
    paths.into_iter().map(str::to_owned).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::{TempDir, tempdir};

    fn wrapper() -> TempDir {
        let root = tempdir().unwrap();
        let dir = root.path().join("gradle/wrapper");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("gradle-wrapper.jar"), []).unwrap();
        fs::write(dir.join("gradle-wrapper.properties"), []).unwrap();
        root
    }

    #[test]
    fn requires_root_script_and_both_regular_wrapper_files() {
        let dir = wrapper();
        let root = dir.path();
        fs::create_dir(root.join("sub")).unwrap();
        fs::write(root.join("sub/build.gradle"), "").unwrap();
        assert!(inspect(root).is_err());
        fs::write(root.join("settings.gradle"), "rootProject.name = 'Example'").unwrap();
        assert_eq!(inspect(root).unwrap().name, "Example");
        for file in ["gradle-wrapper.jar", "gradle-wrapper.properties"] {
            let file = root.join("gradle/wrapper").join(file);
            fs::remove_file(&file).unwrap();
            assert!(inspect(root).is_err());
            fs::create_dir(&file).unwrap();
            assert!(inspect(root).is_err());
            fs::remove_dir(&file).unwrap();
            fs::write(file, []).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn rejects_linked_scripts_wrapper_files_and_parent_directories() {
        use std::os::unix::fs::symlink;
        let dir = wrapper();
        let root = dir.path();
        fs::write(root.join("build.gradle"), "").unwrap();
        fs::write(root.join("settings.gradle.kts"), "").unwrap();
        for path in [
            "settings.gradle.kts",
            "build.gradle",
            "gradle/wrapper/gradle-wrapper.jar",
            "gradle/wrapper/gradle-wrapper.properties",
            "gradle/wrapper",
            "gradle",
        ] {
            let path = root.join(path);
            let real = root.join("original");
            fs::rename(&path, &real).unwrap();
            symlink(&real, &path).unwrap();
            assert!(inspect(root).is_err(), "{}", path.display());
            fs::remove_file(&path).unwrap();
            fs::rename(&real, &path).unwrap();
        }
    }

    #[test]
    fn combines_groovy_kotlin_and_used_catalog_plugins_across_modules() {
        let dir = wrapper();
        let root = dir.path();
        fs::write(
            root.join("settings.gradle.kts"),
            r#"
            rootProject.name = "My Mods"
            include(":loaders:fabric", ":forge")
        "#,
        )
        .unwrap();
        fs::write(
            root.join("gradle/libs.versions.toml"),
            r#"
            [plugins]
            fabric-loom = { id = "net.fabricmc.fabric-loom-remap", version.ref = "loom" }
            arch_loom = "dev.architectury.loom:1.0"
            unused = { id = "org.quiltmc.loom", version = "1.0" }
        "#,
        )
        .unwrap();
        fs::write(
            root.join("build.gradle.kts"),
            r#"plugins { alias(libs.plugins.arch.loom) apply false }"#,
        )
        .unwrap();
        fs::create_dir_all(root.join("loaders/fabric")).unwrap();
        fs::write(
            root.join("loaders/fabric/build.gradle.kts"),
            "plugins { alias(libs.plugins.fabric.loom) }",
        )
        .unwrap();
        fs::create_dir(root.join("forge")).unwrap();
        fs::write(
            root.join("forge/build.gradle"),
            "plugins { id 'net.minecraftforge.gradle' }\napply plugin: 'net.minecraftforge.gradle'",
        )
        .unwrap();
        let project = inspect(root).unwrap();
        assert_eq!(project.name, "My Mods");
        assert_eq!(
            project.environments,
            ["Architectury Loom", "Fabric Loom", "ForgeGradle"]
        );
    }

    #[test]
    fn recognizes_modding_plugins_without_running_scripts() {
        let dir = wrapper();
        let root = dir.path();
        fs::write(
            root.join("build.gradle.kts"),
            r#"
            plugins {
                id("net.neoforged.moddev")
                id("net.neoforged.gradle.userdev")
                id("org.quiltmc.loom")
            }
            apply(plugin = "org.spongepowered.gradle.vanilla")
            error("must not run")
        "#,
        )
        .unwrap();
        assert_eq!(
            inspect(root).unwrap().environments,
            [
                "NeoForge ModDevGradle",
                "NeoForge NeoGradle",
                "Quilt Loom",
                "VanillaGradle"
            ]
        );
    }

    #[test]
    fn custom_build_ignores_comments_strings_generated_and_deep_scripts() {
        let dir = wrapper();
        let root = dir.path();
        fs::write(
            root.join("build.gradle"),
            r#"
            // id 'fabric-loom'
            /* apply plugin: 'org.quiltmc.loom' */
            plugins { id 'custom.loom' }
            println("id 'dev.architectury.loom'")
        "#,
        )
        .unwrap();
        for child in [
            ".gradle/cache",
            "build/generated",
            "one/two/three/four/five",
        ] {
            fs::create_dir_all(root.join(child)).unwrap();
            fs::write(
                root.join(child).join("build.gradle"),
                "plugins { id 'fabric-loom' }",
            )
            .unwrap();
        }
        let project = inspect(root).unwrap();
        assert_eq!(project.root, root);
        assert_eq!(project.name, root.file_name().unwrap().to_str().unwrap());
        assert!(project.environments.is_empty());
    }

    #[test]
    fn preserves_invocation_paths_and_orders_runs_before_builds() {
        let output = "> Task :tasks\n\
            noise - configuration message\n\
            Tasks runnable from root project 'demo'\n\
            ---------------------------------------\n\n\
            Build tasks\n-----------\n\
            build - Assembles and tests\n\
            jar - Creates the jar\n\n\
            Other tasks\n-----------\n\
            runtimeJar\n\
            runSmokeTest\n\
            :tools:runData - Generates data\n\
            runServer - Starts the server\n\
            fabric:runClient - Launches the client\n\
            fabric:runClient\n\
            runClient\n\
            testFixtures - Runs other tasks\n\
            --offline - not a task\n\
            runBad --scan - not one argument\n\n\
            Rules\n-----\nPattern: clean<TaskName>\n\
            BUILD SUCCESSFUL in 1s\n1 actionable task: 1 executed";
        assert_eq!(
            tasks(output),
            [
                "runClient",
                "fabric:runClient",
                "runServer",
                ":tools:runData",
                "runSmokeTest",
                "build",
                "jar",
                "runtimeJar",
                "testFixtures"
            ]
        );
    }

    #[test]
    fn parses_report_fragments_without_inventing_root_tasks() {
        assert_eq!(
            tasks("Starting\r\ncommon:build - Build\r\n:mods:client:runClient\r\n"),
            [":mods:client:runClient", "common:build"]
        );
    }

    #[test]
    fn accepts_only_single_safe_task_paths() {
        for path in [
            "runClient",
            ":build",
            "mod-core:game_1.21:runTest",
            ":a:b:jar",
        ] {
            assert!(valid_task(path), "{path}");
        }
        for path in [
            "",
            ":",
            "::build",
            "mod::run",
            "mod:",
            "--help",
            ":-q",
            "mod:--scan",
            "@file",
            "../gradlew",
            "..:run",
            "run;exit",
            "run client",
            "build\n",
            "foo=bar",
            "run\0",
        ] {
            assert!(!valid_task(path), "{path:?}");
        }
    }
}
