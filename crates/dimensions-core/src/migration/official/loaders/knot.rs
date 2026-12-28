use super::*;

const FABRIC_MAVEN: &str = "https://maven.fabricmc.net/";
const QUILT_MAVEN: &str = "https://maven.quiltmc.org/repository/release/";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Library<'a> {
    name: &'a str,
    url: &'a str,
    #[serde(rename = "md5")]
    _md5: Option<IgnoredAny>,
    #[serde(rename = "sha1")]
    _sha1: Option<IgnoredAny>,
    #[serde(rename = "sha256")]
    _sha256: Option<IgnoredAny>,
    #[serde(rename = "sha512")]
    _sha512: Option<IgnoredAny>,
    #[serde(rename = "size")]
    _size: Option<IgnoredAny>,
}

// Published common + client libraries, grouped by identical classpath:
// https://meta.fabricmc.net/v2/versions/loader/1.20.1
// https://meta.quiltmc.org/v3/versions/loader/1.20.1
fn fabric(version: &str) -> Option<(&'static str, &'static str)> {
    Some(match version {
        "0.20.1" => ("9.10.1", "0.17.5+mixin.0.8.7"),
        "0.20.0" => ("9.11", "0.17.5+mixin.0.8.7"),
        "0.19.4" | "0.19.5" => ("9.10.1", "0.17.4+mixin.0.8.7"),
        "0.19.3" => ("9.10.1", "0.17.3+mixin.0.8.7"),
        "0.19.2" => ("9.9", "0.17.2+mixin.0.8.7"),
        "0.19.0" | "0.19.1" => ("9.9", "0.17.1+mixin.0.8.7"),
        "0.18.4" | "0.18.5" | "0.18.6" => ("9.9", "0.17.0+mixin.0.8.7"),
        "0.17.3" | "0.18.0" | "0.18.1" | "0.18.2" | "0.18.3" => ("9.9", "0.16.5+mixin.0.8.7"),
        "0.17.0" | "0.17.1" | "0.17.2" => ("9.8", "0.16.3+mixin.0.8.7"),
        "0.16.14" => ("9.8", "0.15.5+mixin.0.8.7"),
        "0.16.10" | "0.16.11" | "0.16.12" | "0.16.13" | "0.16.8" | "0.16.9" => {
            ("9.7.1", "0.15.4+mixin.0.8.7")
        }
        "0.16.6" | "0.16.7" => ("9.7.1", "0.15.3+mixin.0.8.7"),
        "0.16.4" | "0.16.5" => ("9.6", "0.15.3+mixin.0.8.7"),
        "0.16.2" | "0.16.3" => ("9.6", "0.15.2+mixin.0.8.7"),
        "0.16.1" => ("9.6", "0.15.1+mixin.0.8.7"),
        "0.16.0" => ("9.6", "0.15.0+mixin.0.8.7"),
        "0.15.10" | "0.15.11" => ("9.6", "0.13.3+mixin.0.8.5"),
        _ => return None,
    })
}

fn quilt(version: &str) -> Option<(&'static str, &'static str, &'static str, &'static str)> {
    Some(match version {
        "0.24.0" => ("9.6", "0.12.5+mixin.0.8.5", "1.2.0", "0.10.1"),
        "0.23.0" | "0.23.1" => ("9.6", "0.12.5+mixin.0.8.5", "1.1.0", "0.8.6"),
        "0.26.4" => ("9.6", "0.15.3+mixin.0.8.7", "1.3.1", "0.10.4"),
        "0.26.0" | "0.26.1" | "0.26.3" => ("9.6", "0.13.3+mixin.0.8.5", "1.3.1", "0.10.1"),
        "0.26.2" => ("9.6", "0.15.0+mixin.0.8.7", "1.3.1", "0.10.4"),
        "0.25.0" => ("9.6", "0.12.5+mixin.0.8.5", "1.3.0", "0.10.1"),
        "0.27.1" | "0.28.0" | "0.28.1" => ("9.7.1", "0.15.4+mixin.0.8.7", "1.3.1", ""),
        "0.27.0" => ("9.7.1", "0.15.3+mixin.0.8.7", "1.3.1", ""),
        "0.30.0" => ("9.9", "0.17.2+mixin.0.8.7", "1.3.3", ""),
        "0.30.1" => ("9.10.1", "0.17.3+mixin.0.8.7", "1.3.3", ""),
        "0.30.2" => ("9.10.1", "0.17.4+mixin.0.8.7", "1.3.3", ""),
        "0.29.0" | "0.29.1" => ("9.8", "0.15.5+mixin.0.8.7", "1.3.1", ""),
        "0.29.2" => ("9.8", "0.16.3+mixin.0.8.7", "1.3.1", ""),
        _ => return None,
    })
}

pub(super) fn identify<'a>(overlay: Overlay<'a, Library<'a>>) -> Option<(&'a str, Loader)> {
    let game = overlay.inherits_from;
    let mapped = manifest::java_major(game)? < 25;
    let id = overlay.id.strip_suffix(game)?.strip_suffix('-')?;
    let mut modules = HashMap::new();
    for library in overlay.libraries {
        let (module, version) = library.name.rsplit_once(':')?;
        let repo = if module.starts_with("org.quiltmc:") {
            QUILT_MAVEN
        } else {
            FABRIC_MAVEN
        };
        if library.url != repo || modules.insert(module, version).is_some() {
            return None;
        }
    }
    let mut require =
        |name: &str, version: &str| (modules.remove(name) == Some(version)).then_some(());
    if mapped {
        require("net.fabricmc:intermediary", game)?;
    }
    let Template { game: args, jvm } = overlay.arguments;
    if !args.is_empty() {
        return None;
    }
    const FLAGS: [&str; 2] = ["-XX:+UnlockDiagnosticVMOptions", "-XX:-UseBASE64Intrinsics"];
    let (loader, asm, mixin) = match overlay.main_class {
        FABRIC => {
            let version = id.strip_prefix("fabric-loader-")?;
            let (asm, mixin) = fabric(version)?;
            if !crate::fabric::compatible(game, version)
                || !(jvm == FLAGS
                    || jvm
                        == [
                            FLAGS[0],
                            FLAGS[1],
                            "-DFabricMcEmu= net.minecraft.client.main.Main ",
                        ])
            {
                return None;
            }
            require("net.fabricmc:fabric-loader", version)?;
            (Loader::Fabric(version.to_owned()), asm, mixin)
        }
        crate::quilt::MAIN => {
            let version = id.strip_prefix("quilt-loader-")?;
            let (asm, mixin, config, remapper) = quilt(version)?;
            if (!mapped && !version.starts_with("0.30.")) || jvm != FLAGS {
                return None;
            }
            require("org.quiltmc:quilt-loader", version)?;
            require("org.quiltmc:quilt-config", config)?;
            require("org.quiltmc:quilt-json5", "1.0.4+final")?;
            if mapped {
                require("org.quiltmc:hashed", game)?;
            }
            if !remapper.is_empty() {
                require("net.fabricmc:tiny-mappings-parser", "0.3.0+build.17")?;
                require("net.fabricmc:tiny-remapper", remapper)?;
                require("net.fabricmc:access-widener", "2.1.0")?;
            }
            (Loader::Quilt(version.to_owned()), asm, mixin)
        }
        _ => return None,
    };
    for module in [
        "org.ow2.asm:asm",
        "org.ow2.asm:asm-analysis",
        "org.ow2.asm:asm-commons",
        "org.ow2.asm:asm-tree",
        "org.ow2.asm:asm-util",
    ] {
        require(module, asm)?;
    }
    require("net.fabricmc:sponge-mixin", mixin)?;
    modules.is_empty().then_some((game, loader))
}
