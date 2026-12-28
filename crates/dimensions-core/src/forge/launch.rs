use super::{GAME, INVALID, selected};
use crate::{download::Artifact, library::Instance};
use std::{
    env,
    ffi::OsString,
    path::{Path, PathBuf},
    process::Command,
};

pub(crate) const MAIN: &str = "cpw.mods.bootstraplauncher.BootstrapLauncher";
const NETWORK: &str = "-Djava.net.preferIPv6Addresses=system";
const IGNORE: &str = "-DignoreList=bootstraplauncher,securejarhandler,asm-commons,asm-util,asm-analysis,asm-tree,asm,JarJarFileSystems,client-extra,fmlcore,javafmllanguage,lowcodelanguage,mclanguage,forge-,";
const MERGE: &str = "-DmergeModules=jna-5.10.0.jar,jna-platform-5.10.0.jar";
const FLAGS: [&str; 10] = [
    "--add-modules",
    "ALL-MODULE-PATH",
    "--add-opens",
    "java.base/java.util.jar=cpw.mods.securejarhandler",
    "--add-opens",
    "java.base/java.lang.invoke=cpw.mods.securejarhandler",
    "--add-exports",
    "java.base/sun.security.util=cpw.mods.securejarhandler",
    "--add-exports",
    "jdk.naming.dns/com.sun.jndi.dns=java.naming",
];
const MODULES: [&str; 8] = [
    "cpw/mods/bootstraplauncher",
    "cpw/mods/securejarhandler",
    "org/ow2/asm/asm-commons",
    "org/ow2/asm/asm-util",
    "org/ow2/asm/asm-analysis",
    "org/ow2/asm/asm-tree",
    "org/ow2/asm/asm",
    "net/minecraftforge/JarJarFileSystems",
];

pub(super) fn build(version: &str) -> &str {
    version.strip_prefix("1.20.1-").unwrap()
}

pub(super) fn game(version: &str) -> [&str; 10] {
    [
        "--launchTarget",
        "forgeclient",
        "--fml.forgeVersion",
        build(version),
        "--fml.mcVersion",
        GAME,
        "--fml.forgeGroup",
        "net.minecraftforge",
        "--fml.mcpVersion",
        "20230612.114412",
    ]
}

fn modules<'a>(
    root: &Path,
    libraries: impl Iterator<Item = &'a Path> + Clone,
) -> Result<Vec<&'a Path>, String> {
    MODULES
        .iter()
        .map(|module| {
            let dir = root.join(module);
            let mut matches = libraries
                .clone()
                .filter(|p| p.parent().and_then(Path::parent) == Some(&dir));
            let path = matches
                .next()
                .ok_or_else(|| format!("Missing Forge module: {module}"))?;
            if matches.next().is_some() {
                return Err(format!("Ambiguous Forge module: {module}"));
            }
            Ok(path)
        })
        .collect()
}

pub(super) fn validate(jvm: &[String], libraries: &[Artifact]) -> Result<(), String> {
    let [network, ignore, merge, directory, flag, paths, tail @ ..] = jvm else {
        return Err(INVALID.into());
    };
    let root = Path::new("libraries");
    let modules = modules(root, libraries.iter().map(|f| f.path.as_path()))?;
    if network != NETWORK
        || ignore.strip_prefix(IGNORE) != Some("${version_name}.jar")
        || merge != MERGE
        || directory != "-DlibraryDirectory=${library_directory}"
        || flag != "-p"
        || !paths
            .split("${classpath_separator}")
            .map(|s| s.strip_prefix("${library_directory}/").map(Path::new))
            .eq(modules.iter().map(|p| p.strip_prefix(root).ok()))
        || tail != FLAGS
    {
        return Err(INVALID.into());
    }
    Ok(())
}

pub(crate) fn jvm(
    cmd: &mut Command,
    row: &Instance,
    cache: &Path,
    libraries: &[PathBuf],
) -> Result<(), String> {
    selected(row)?.ok_or("Expected a Forge instance")?;
    let root = cache.join("libraries");
    let modules = modules(&root, libraries.iter().map(PathBuf::as_path))?;
    let module_path = env::join_paths(modules).map_err(|_| "Invalid Forge module path")?;
    let mut property = OsString::from("-DlibraryDirectory=");
    property.push(root);
    // BootstrapLauncher must not treat the launcher's temporary class directory
    // (containing AuthenticatedLaunch in the unnamed package) as a mod module.
    cmd.arg(NETWORK)
        .arg(format!("{IGNORE}{GAME}.jar,.tmp"))
        .arg(MERGE)
        .arg(property)
        .arg("-p")
        .arg(module_path)
        .args(FLAGS);
    Ok(())
}

pub(crate) fn game_args(cmd: &mut Command, row: &Instance) -> Result<(), String> {
    if let Some(version) = selected(row)? {
        cmd.args(game(version));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge::tests::instance;

    #[test]
    fn launch_uses_exact_modules_and_separates_loader_and_game_versions() {
        let root = Path::new("cache with spaces");
        let dir = root.join("libraries");
        let row = instance("1.20.1-47.2.0");
        let mut libs: Vec<_> = MODULES
            .iter()
            .rev()
            .map(|m| dir.join(m).join("1/lib-1.jar"))
            .collect();
        let mut cmd = Command::new("java");
        jvm(&mut cmd, &row, root, &libs).unwrap();
        cmd.arg(MAIN);
        game_args(&mut cmd, &row).unwrap();
        let args: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
        let p = args.iter().position(|s| *s == "-p").unwrap();
        assert!(env::split_paths(args[p + 1]).eq(libs.iter().rev().cloned()));
        assert!(args.contains(&format!("-DlibraryDirectory={}", dir.display()).as_str()));
        assert!(args.ends_with(&[
            MAIN,
            "--launchTarget",
            "forgeclient",
            "--fml.forgeVersion",
            "47.2.0",
            "--fml.mcVersion",
            "1.20.1",
            "--fml.forgeGroup",
            "net.minecraftforge",
            "--fml.mcpVersion",
            "20230612.114412"
        ]));
        libs.push(libs[0].clone());
        assert!(jvm(&mut cmd, &row, root, &libs).is_err());
        assert!(jvm(&mut cmd, &row, root, &libs[2..]).is_err());
    }
}
