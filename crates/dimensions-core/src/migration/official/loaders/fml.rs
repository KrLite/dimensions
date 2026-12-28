use super::*;

// Runtime modules from the installers' version.json, not install_profile.json.
// Install-time processors and client/universal jars are not launcher libraries.
const COMMON: &[&str] = &[
    "com.electronwill.night-config:core",
    "com.electronwill.night-config:toml",
    "net.jodah:typetools",
    "net.minecrell:terminalconsoleappender",
    "org.apache.maven:maven-artifact",
    "org.jline:jline-reader",
    "org.jline:jline-terminal",
    "org.ow2.asm:asm",
    "org.ow2.asm:asm-analysis",
    "org.ow2.asm:asm-commons",
    "org.ow2.asm:asm-tree",
    "org.ow2.asm:asm-util",
];

const FORGE: &[&str] = &[
    "cpw.mods:bootstraplauncher",
    "cpw.mods:modlauncher",
    "cpw.mods:securejarhandler",
    "net.minecraftforge:JarJarFileSystems",
    "net.minecraftforge:JarJarMetadata",
    "net.minecraftforge:JarJarSelector",
    "net.minecraftforge:accesstransformers",
    "net.minecraftforge:coremods",
    "net.minecraftforge:eventbus",
    "net.minecraftforge:fmlloader",
    "net.minecraftforge:forgespi",
    "net.minecraftforge:mergetool",
    "net.minecraftforge:unsafe",
    "org.antlr:antlr4-runtime",
    "org.openjdk.nashorn:nashorn-core",
    "org.spongepowered:mixin",
];

const NEOFORGE: &[&str] = &[
    "com.google.errorprone:error_prone_annotations",
    "com.google.guava:listenablefuture",
    "com.google.j2objc:j2objc-annotations",
    "net.fabricmc:sponge-mixin",
    "net.neoforged.accesstransformers:at-parser",
    "net.neoforged.fancymodloader:earlydisplay",
    "net.neoforged.fancymodloader:loader",
    "net.neoforged:JarJarMetadata",
    "net.neoforged:JarJarSelector",
    "net.neoforged:accesstransformers",
    "net.neoforged:bus",
    "net.neoforged:mergetool",
    "net.neoforged:srgutils",
    "org.codehaus.plexus:plexus-utils",
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Library<'a> {
    name: &'a str,
    #[serde(borrow)]
    downloads: Downloads<'a>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Downloads<'a> {
    #[serde(borrow)]
    artifact: Artifact<'a>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Artifact<'a> {
    path: &'a str,
    url: &'a str,
    sha1: &'a str,
    size: u64,
}

type Classpath<'a> = HashMap<&'a str, (&'a str, &'a str)>;

fn classpath<'a>(libraries: Vec<Library<'a>>, neo: bool) -> Option<Classpath<'a>> {
    let (allowed, optional, repository) = if neo {
        (
            NEOFORGE,
            "org.jspecify:jspecify",
            "https://maven.neoforged.net/releases/",
        )
    } else {
        (
            FORGE,
            "net.minecraftforge:fmlearlydisplay",
            "https://maven.minecraftforge.net/",
        )
    };
    let required = COMMON.len() + allowed.len();
    if !(required..=required + 1).contains(&libraries.len()) {
        return None;
    }
    let mut modules = HashMap::with_capacity(libraries.len());
    for lib in libraries {
        let file = lib.downloads.artifact;
        let name = lib.name.strip_suffix(":api").unwrap_or(lib.name);
        let (module, version) = name.rsplit_once(':')?;
        if !(COMMON.contains(&module) || allowed.contains(&module) || module == optional)
            || module.ends_with(":mergetool") != (name != lib.name)
            || !version.starts_with(|c: char| c.is_ascii_digit())
            || !version
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b".-_+".contains(&c))
            || version.contains("..")
            || version.ends_with('.')
            || modules.insert(module, (version, file.path)).is_some()
        {
            return None;
        }
        let (group, artifact) = module.split_once(':')?;
        let classifier = if name == lib.name { "" } else { "-api" };
        if file.path
            != format!(
                "{}/{artifact}/{version}/{artifact}-{version}{classifier}.jar",
                group.replace('.', "/")
            )
            || !(file.url.strip_prefix(repository) == Some(file.path)
                || file.url.strip_prefix("https://libraries.minecraft.net/") == Some(file.path))
            || file.size == 0
            || file.sha1.len() != 40
            || !file.sha1.bytes().all(|c| c.is_ascii_hexdigit())
        {
            return None;
        }
    }
    (modules.len() == required + usize::from(modules.contains_key(optional))).then_some(modules)
}

// Published NeoForm 1 builds in the NeoForge Maven catalog through 26.4.1.7-beta.
// The 26.2 branch switched installer formats at 26.2.0.28-beta.
fn neo_release(game: &str, version: &str) -> bool {
    let Some(build) = crate::loader_catalog::neo_prefix(game).and_then(|p| version.strip_prefix(p))
    else {
        return false;
    };
    let beta = build.strip_suffix("-beta");
    let number = beta.unwrap_or(build);
    let Some(n) = crate::loader_catalog::number(number) else {
        return false;
    };
    if number.len() > 1 && number.starts_with('0') {
        return false;
    }
    match (game, beta.is_some(), n) {
        ("26.1", true, 1..=19) => n != 9,
        ("26.1.1", true, 0..=15) => !matches!(n, 9 | 12),
        ("26.1.2", true, 0..=70) => n != 32,
        ("26.1.2", false, 71..=130) => !matches!(n, 118 | 119),
        ("26.2", true, 0..=27) => true,
        ("26.3", true, 0..=75) => !matches!(n, 15 | 32),
        ("26.3", false, 76..=119) => !matches!(n, 81 | 82 | 96),
        ("26.4", true, 0..=34) => n != 29,
        ("26.4.1", true, 0..=7) => true,
        _ => false,
    }
}

const NETWORK: &str = "-Djava.net.preferIPv6Addresses=system";
const DIRECTORY: &str = "-DlibraryDirectory=${library_directory}";

fn forge_template(template: &Template<'_>, modules: &Classpath<'_>, build: &str) -> bool {
    let [network, ignore, merge, directory, flag, paths, tail @ ..] = template.jvm.as_slice()
    else {
        return false;
    };
    template.game
        == [
            "--launchTarget",
            "forgeclient",
            "--fml.forgeVersion",
            build,
            "--fml.mcVersion",
            "1.20.1",
            "--fml.forgeGroup",
            "net.minecraftforge",
            "--fml.mcpVersion",
            "20230612.114412",
        ]
        && *network == NETWORK
        && *ignore
            == "-DignoreList=bootstraplauncher,securejarhandler,asm-commons,asm-util,asm-analysis,asm-tree,asm,JarJarFileSystems,client-extra,fmlcore,javafmllanguage,lowcodelanguage,mclanguage,forge-,${version_name}.jar"
        && *merge == "-DmergeModules=jna-5.10.0.jar,jna-platform-5.10.0.jar"
        && *directory == DIRECTORY
        && *flag == "-p"
        && paths
            .split("${classpath_separator}")
            .map(|p| p.strip_prefix("${library_directory}/"))
            .eq([
                "cpw.mods:bootstraplauncher",
                "cpw.mods:securejarhandler",
                "org.ow2.asm:asm-commons",
                "org.ow2.asm:asm-util",
                "org.ow2.asm:asm-analysis",
                "org.ow2.asm:asm-tree",
                "org.ow2.asm:asm",
                "net.minecraftforge:JarJarFileSystems",
            ]
            .map(|name| Some(modules[name].1)))
        && tail
            == [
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
            ]
}

pub(super) fn identify<'a>(overlay: Overlay<'a, Library<'a>>) -> Option<(&'a str, Loader)> {
    let game = overlay.inherits_from;
    let template = overlay.arguments;
    let loader = match overlay.main_class {
        crate::forge::MAIN => {
            let build = overlay.id.strip_prefix("1.20.1-forge-")?;
            let version = format!("{game}-{build}");
            if !crate::forge::pinned(game, &version) {
                return None;
            }
            let modules = classpath(overlay.libraries, false)?;
            if modules["net.minecraftforge:fmlloader"].0 != version
                || modules
                    .get("net.minecraftforge:fmlearlydisplay")
                    .is_some_and(|(v, _)| *v != version)
                || !forge_template(&template, &modules, build)
            {
                return None;
            }
            Loader::Forge(version)
        }
        NEO => {
            let version = overlay.id.strip_prefix("neoforge-")?;
            // The FML library version is NOT the NeoForge version. Check the
            // installer's fixed metadata against the ID rather than importing FML.
            if !neo_release(game, version)
                || template.game
                    != [
                        "--fml.neoForgeVersion",
                        version,
                        "--fml.mcVersion",
                        game,
                        "--fml.neoFormVersion",
                        "1",
                    ]
                || template.jvm
                    != [
                        NETWORK,
                        DIRECTORY,
                        "--add-opens",
                        "java.base/java.lang.invoke=ALL-UNNAMED",
                        "--add-exports",
                        "jdk.naming.dns/com.sun.jndi.dns=java.naming",
                    ]
            {
                return None;
            }
            let modules = classpath(overlay.libraries, true)?;
            if modules["net.neoforged.fancymodloader:loader"].0
                != modules["net.neoforged.fancymodloader:earlydisplay"].0
            {
                return None;
            }
            Loader::NeoForge(version.into())
        }
        _ => return None,
    };
    Some((game, loader))
}
