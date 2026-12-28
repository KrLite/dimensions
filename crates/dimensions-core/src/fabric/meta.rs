use serde::{
    Deserialize, Deserializer, Serialize,
    de::{self, IgnoredAny, SeqAccess, Visitor},
};

use super::{
    EMPTY, INTERMEDIARY, INVALID, JAR_SIZES, LOADER, MAVEN, RUNTIME, Versions, valid_sha1,
};

const CLIENT: &str = "net.fabricmc.loader.impl.launch.knot.KnotClient";

pub(super) type Release = [u16; 3];

fn number(s: &str) -> Option<u16> {
    if s.len() > 5 || (s.len() > 1 && s.starts_with('0')) || !s.bytes().all(|b| b.is_ascii_digit())
    {
        return None;
    }
    s.parse().ok()
}

pub(super) fn release(loader: &str) -> Option<Release> {
    if loader.len() > 17 {
        return None;
    }
    let (major, rest) = loader.split_once('.')?;
    let (minor, patch) = rest.split_once('.')?;
    let version = [number(major)?, number(minor)?, number(patch)?];
    (version >= [0, 15, 10]).then_some(version)
}

#[derive(Clone, Copy)]
pub(super) struct Game<'a> {
    pub id: &'a str,
    pub mappings: &'a str,
    minimum: Release,
}

impl<'a> Game<'a> {
    pub fn new(id: &'a str) -> Result<Self, String> {
        let invalid = "Unsupported Minecraft version for Fabric";
        if id.len() > 64
            || id.contains("..")
            || id.ends_with(['.', '-'])
            || !id
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b".-".contains(&b))
        {
            return Err(invalid.into());
        }
        // Meta returns historical loaders even before support for a snapshot cycle's
        // version format. Date-based clients also need unobfuscated game support.
        let base = id.split('-').next().unwrap();
        let (minimum, mappings) = if let Some((year, week)) = base.split_once('w') {
            let year = number(year).ok_or(invalid)?;
            let (week, suffix) = week.split_at_checked(2).ok_or(invalid)?;
            if suffix.is_empty() || !suffix.bytes().all(|b| b.is_ascii_lowercase()) || base != id {
                return Err(invalid.into());
            }
            let week = week
                .parse::<u16>()
                .ok()
                .filter(|w| (1..=53).contains(w))
                .ok_or(invalid)?;
            match (year, week) {
                (26..=99, _) => ([0, 18, 6], EMPTY),
                (25, 41..) => ([0, 17, 3], id),
                (25, 31..) => ([0, 17, 0], id),
                (25, 15..) => ([0, 16, 13], id),
                (25, 14) => ([0, 16, 11], id),
                (25, _) => ([0, 16, 10], id),
                (24, 44..) => ([0, 16, 9], id),
                (24, 33..) => ([0, 16, 2], id),
                (24, 18..) => ([0, 15, 11], id),
                (24, _) | (23, 51..) => ([0, 15, 10], id),
                _ => return Err(invalid.into()),
            }
        } else {
            let (major, tail) = base.split_once('.').ok_or(invalid)?;
            let (minor, patch) = tail.split_once('.').unwrap_or((tail, "0"));
            match (
                number(major).ok_or(invalid)?,
                number(minor).ok_or(invalid)?,
                number(patch).ok_or(invalid)?,
            ) {
                (26..=99, 1.., _) => ([0, 18, 4], EMPTY),
                (1, 21, 11..) => ([0, 17, 3], id),
                (1, 21, 9..) => ([0, 17, 0], id),
                (1, 21, 6..) => ([0, 16, 13], id),
                (1, 21, 5) => ([0, 16, 10], id),
                (1, 21, 4) => ([0, 16, 9], id),
                (1, 21, 2..) => ([0, 16, 2], id),
                (1, 21, _) => ([0, 15, 11], id),
                (1, 16..=20, _) if crate::manifest::supported_id(id) => ([0, 15, 10], id),
                _ => return Err(invalid.into()),
            }
        };
        Ok(Self {
            id,
            mappings,
            minimum,
        })
    }

    pub fn release(self, loader: &str) -> Option<Release> {
        release(loader).filter(|v| *v >= self.minimum)
    }
}

#[derive(Deserialize, Serialize)]
pub(super) struct Meta<'a> {
    #[serde(borrow)]
    loader: Coordinate<'a>,
    intermediary: Coordinate<'a>,
    #[serde(rename = "launcherMeta")]
    launcher: Launcher<'a>,
}

#[derive(Deserialize, Serialize)]
struct Coordinate<'a> {
    version: &'a str,
    maven: &'a str,
}

impl Coordinate<'_> {
    fn matches(&self, module: &str, version: &str) -> bool {
        self.version == version && self.maven.rsplit_once(':') == Some((module, version))
    }
}

#[derive(Deserialize, Serialize)]
struct Launcher<'a> {
    version: u32,
    min_java_version: u32,
    #[serde(rename = "mainClass", borrow)]
    main: Main<'a>,
    libraries: Libraries<'a>,
}

#[derive(Deserialize, Serialize)]
struct Main<'a> {
    client: &'a str,
}

#[derive(Deserialize, Serialize)]
struct Libraries<'a> {
    #[serde(borrow)]
    common: Vec<Library<'a>>,
    client: Vec<Library<'a>>,
}

#[derive(Deserialize, Serialize)]
struct Library<'a> {
    name: &'a str,
    url: &'a str,
    size: u64,
    sha1: &'a str,
}

impl<'a> Meta<'a> {
    pub fn parse(bytes: &'a [u8], game: Game<'_>, loader: &str) -> Result<Self, String> {
        let meta: Self = serde_json::from_slice(bytes).map_err(|_| INVALID)?;
        if !meta.valid(game, loader) {
            return Err(INVALID.into());
        }
        Ok(meta)
    }

    fn libraries(&self) -> impl Iterator<Item = &Library<'a>> {
        let libraries = &self.launcher.libraries;
        libraries.common.iter().chain(&libraries.client)
    }

    pub fn valid(&self, game: Game<'_>, loader: &str) -> bool {
        let java = if game.mappings == EMPTY { 25 } else { 21 };
        if !self.loader.matches(LOADER, loader)
            || !self.intermediary.matches(INTERMEDIARY, game.mappings)
            || self.launcher.version != 2
            || self.launcher.main.client != CLIENT
            || !(1..=java).contains(&self.launcher.min_java_version)
        {
            return false;
        }
        let mut seen = [false; RUNTIME.len()];
        for lib in self.libraries() {
            let Some((module, version)) = lib.name.rsplit_once(':') else {
                return false;
            };
            let Some(index) = RUNTIME.iter().position(|item| item.0 == module) else {
                return false;
            };
            if seen[index]
                || lib.url.strip_suffix('/').unwrap_or(lib.url) != MAVEN
                || !JAR_SIZES.contains(&lib.size)
                || !valid_sha1(lib.sha1)
                || version.len() > 64
                || !version.starts_with(|c: char| c.is_ascii_digit())
                || version.ends_with('.')
                || version.contains("..")
                || !version
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-+_".contains(&b))
            {
                return false;
            }
            seen[index] = true;
        }
        seen.into_iter().all(|v| v)
    }

    pub fn runtime(&self) -> impl Iterator<Item = (&'a str, &'a str, u64, &'a str)> {
        self.libraries().map(|lib| {
            let (module, version) = lib.name.rsplit_once(':').unwrap();
            (module, version, lib.size, lib.sha1)
        })
    }
}

pub(super) fn versions(game: Game<'_>, bytes: &[u8]) -> Result<Versions, String> {
    // v1 and LaunchWrapper entries have different shapes and no dependency digests.
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Entry<'a> {
        Modern(#[serde(borrow)] Meta<'a>),
        Other(IgnoredAny),
    }
    struct Catalog<'a>(Game<'a>);
    impl<'de> Visitor<'de> for Catalog<'_> {
        type Value = Versions;

        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("Fabric loader profiles")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut rows: A) -> Result<Versions, A::Error> {
            let mut versions = Versions::new();
            for _ in 0..super::MAX_VERSIONS {
                match rows.next_element()? {
                    None => return Ok(versions),
                    Some(Entry::Modern(meta)) if meta.valid(self.0, meta.loader.version) => {
                        if let Some(key) = self.0.release(meta.loader.version) {
                            versions
                                .entry(key)
                                .or_insert_with(|| meta.loader.version.into());
                        }
                    }
                    _ => (),
                }
            }
            if rows.next_element::<IgnoredAny>()?.is_some() {
                return Err(de::Error::custom("Too many Fabric versions"));
            }
            Ok(versions)
        }
    }
    let mut json = serde_json::Deserializer::from_slice(bytes);
    let versions = json.deserialize_seq(Catalog(game)).map_err(|_| INVALID)?;
    json.end().map_err(|_| INVALID)?;
    Ok(versions)
}
