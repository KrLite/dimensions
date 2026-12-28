use super::{Loader, object};
use crate::{fabric, forge, manifest};
use serde::Deserialize;

const VANILLA: &str = "net.minecraft.client.main.Main";
const FABRIC: &str = "net.fabricmc.loader.impl.launch.knot.KnotClient";

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Profile<'a> {
    id: String,
    client_version: Option<&'a str>,
    inherits_from: Option<&'a str>,
    jar: Option<String>,
    main_class: Option<&'a str>,
    #[serde(borrow)]
    libraries: Option<Vec<Library<'a>>>,
    downloads: Option<Downloads<'a>>,
    #[serde(default)]
    root: bool,
    patches: Option<Vec<Profile<'a>>>,
    version: Option<&'a str>,
    priority: Option<i32>,
}

#[derive(Deserialize)]
struct Library<'a> {
    name: &'a str,
    rules: Option<serde::de::IgnoredAny>,
}

#[derive(Deserialize)]
struct Downloads<'a> {
    #[serde(borrow)]
    client: Client<'a>,
}

#[derive(Deserialize, PartialEq)]
struct Client<'a> {
    sha1: &'a str,
    size: u64,
}

#[derive(PartialEq)]
enum Component<'a> {
    Vanilla,
    Fabric(&'a str),
    Forge(&'a str),
}

pub(super) fn parse(text: &str, name: &str) -> Option<(String, Loader)> {
    let profile: Profile = object(text)?;
    // Both launchers resolve a top-level parent as a sibling version. Even a
    // plausible Mojang ID cannot establish that sibling's contents in source.
    if profile.id != name
        || profile.inherits_from.is_some()
        || profile.jar.as_deref().is_some_and(|jar| jar != name)
        || profile.version.is_some()
        || profile.priority.is_some()
    {
        return None;
    }
    let (game, component) = if let Some(patches) = &profile.patches {
        profile.patched(patches)?
    } else {
        // PCL's MergeJson replaces id with the instance name and retains
        // clientVersion. Unmodified Mojang profiles have the exact ID instead.
        let game = profile.client_version.unwrap_or(name);
        let (_, component) = profile.client(game)?;
        (game, component)
    };
    if !manifest::supported_id(game) || (name != game && manifest::supported_id(name)) {
        return None;
    }
    let loader = match component {
        Component::Vanilla => Loader::Vanilla,
        Component::Fabric(v) => Loader::Fabric(v.to_owned()),
        Component::Forge(v) => Loader::Forge(v.to_owned()),
    };
    Some((game.to_owned(), loader))
}

impl<'a> Profile<'a> {
    fn patched(&self, patches: &[Self]) -> Option<(&'a str, Component<'a>)> {
        // HMCL writes a root with a game patch and optionally a loader. Newer
        // releases also materialize the merged launch profile at the root.
        let [base, rest @ ..] = patches else {
            return None;
        };
        let game = base.version?;
        if !self.root
            || self.client_version.is_some_and(|v| v != game)
            || base.id != "game"
            || base.priority != Some(0)
            || base.inherits_from.is_some()
            || patches
                .iter()
                .any(|p| p.root || p.patches.is_some() || p.jar.is_some())
        {
            return None;
        }
        let (client, Component::Vanilla) = base.client(game)? else {
            return None;
        };
        let component = match rest {
            [] => Component::Vanilla,
            [patch] if patch.priority == Some(30000) && patch.downloads.is_none() => {
                // Forge preserves its installer inheritsFrom *inside* the patch.
                // It refers to the embedded game, not an additional file.
                let loader = patch.component(game)?;
                match loader {
                    Component::Fabric(v)
                        if patch.id == "fabric"
                            && patch.version == Some(v)
                            && patch.inherits_from.is_none() => {}
                    Component::Forge(v)
                        if patch.id == "forge"
                            && patch.version == Some(v.split_once('-')?.1)
                            && patch.inherits_from == Some(game) => {}
                    _ => return None,
                }
                loader
            }
            _ => return None,
        };
        if self.main_class.is_some() || self.libraries.is_some() || self.downloads.is_some() {
            let (merged, loader) = self.client(game)?;
            if merged != client || loader != component {
                return None;
            }
        }
        Some((game, component))
    }

    fn client(&self, game: &str) -> Option<(&Client<'a>, Component<'a>)> {
        let client = &self.downloads.as_ref()?.client;
        if client.size == 0
            || client.sha1.len() != 40
            || !client.sha1.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        Some((client, self.component(game)?))
    }

    fn component(&self, game: &str) -> Option<Component<'a>> {
        if self.client_version.is_some_and(|v| v != game) {
            return None;
        }
        let main = self.main_class?;
        let mut brigadier = false;
        let (mut loader, mut mappings) = (None, None);
        let (mut forge, mut fml, mut display) = (None, None, None);
        for lib in self.libraries.as_ref()? {
            let mut parts = lib.name.split(':');
            let (group, artifact, version) = (parts.next()?, parts.next()?, parts.next()?);
            if artifact.is_empty() || version.is_empty() {
                return None;
            }
            let slot = match (group, artifact) {
                ("com.mojang", "brigadier") => {
                    brigadier = true;
                    continue;
                }
                ("net.fabricmc", "fabric-loader") if main == FABRIC => &mut loader,
                ("net.fabricmc", "intermediary") if main == FABRIC => &mut mappings,
                ("net.fabricmc", "sponge-mixin") if main == FABRIC => continue,
                ("net.minecraftforge", "forge") if main == forge::MAIN => &mut forge,
                ("net.minecraftforge", "fmlloader") if main == forge::MAIN => &mut fml,
                ("net.minecraftforge", "fmlearlydisplay") if main == forge::MAIN => &mut display,
                // Don't silently classify foreign or mixed loader stacks as vanilla.
                (
                    "net.minecraftforge"
                    | "cpw.mods"
                    | "org.antlr"
                    | "com.electronwill.night-config"
                    | "org.apache.maven"
                    | "net.jodah"
                    | "net.minecrell"
                    | "org.jline"
                    | "org.spongepowered"
                    | "org.openjdk.nashorn",
                    _,
                ) if main == forge::MAIN => continue,
                (
                    "at.yawk.lz4"
                    | "ca.weblite"
                    | "com.azure"
                    | "com.fasterxml.jackson.core"
                    | "com.github.oshi"
                    | "com.github.stephenc.jcip"
                    | "com.google.code.gson"
                    | "com.google.guava"
                    | "com.ibm.icu"
                    | "com.microsoft.azure"
                    | "com.mojang"
                    | "com.nimbusds"
                    | "com.paulscode"
                    | "commons-codec"
                    | "commons-io"
                    | "commons-logging"
                    | "io.netty"
                    | "it.unimi.dsi"
                    | "net.java.dev.jna"
                    | "net.java.jinput"
                    | "net.java.jutils"
                    | "net.minidev"
                    | "net.sf.jopt-simple"
                    | "org.apache.commons"
                    | "org.apache.httpcomponents"
                    | "org.apache.logging.log4j"
                    | "org.jcraft"
                    | "org.joml"
                    | "org.jspecify"
                    | "org.lwjgl"
                    | "org.lz4"
                    | "org.ow2.asm"
                    | "org.slf4j"
                    | "oshi-project",
                    _,
                ) => continue,
                _ => return None,
            };
            if parts.next().is_some() || lib.rules.is_some() || slot.replace(version).is_some() {
                return None;
            }
        }
        if self.downloads.is_some() && !brigadier {
            return None;
        }
        match main {
            VANILLA => Some(Component::Vanilla),
            FABRIC => {
                let v = loader?;
                // Unobfuscated clients omit intermediary or use Fabric Meta's empty mapping.
                let mapped = if manifest::java_major(game) == Some(25) {
                    mappings.is_none_or(|s| s == "0.0.0")
                } else {
                    mappings == Some(game)
                };
                (mapped && fabric::valid_loader(v)).then_some(Component::Fabric(v))
            }
            forge::MAIN => {
                let v = forge.or(fml)?;
                (fml.is_none_or(|s| s == v)
                    && display.is_none_or(|s| s == v)
                    && forge::pinned(game, v))
                .then_some(Component::Forge(v))
            }
            _ => None,
        }
    }
}
