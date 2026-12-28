use super::*;

mod fml;
mod knot;

const FABRIC: &str = "net.fabricmc.loader.impl.launch.knot.KnotClient";
const NEO: &str = "net.neoforged.fml.startup.Client";

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Overlay<'a, L> {
    id: &'a str,
    inherits_from: &'a str,
    main_class: &'a str,
    #[serde(rename = "type")]
    kind: &'a str,
    libraries: Vec<L>,
    #[serde(borrow)]
    arguments: Template<'a>,
    #[serde(rename = "time")]
    _time: IgnoredAny,
    #[serde(rename = "releaseTime")]
    _release: IgnoredAny,
    #[serde(rename = "_comment_")]
    _comment: Option<IgnoredAny>,
    #[serde(rename = "logging")]
    _logging: Option<Empty>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Empty {}

// Match only fixed installer templates. Never derive a version, memory setting,
// path or any other candidate field from JVM/game options.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Template<'a> {
    #[serde(borrow)]
    game: Vec<&'a str>,
    #[serde(borrow)]
    jvm: Vec<&'a str>,
}

pub(super) fn recognizes(id: &str) -> bool {
    id.len() <= 100
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b".-".contains(&c))
        && (id.starts_with("fabric-loader-")
            || id.starts_with("quilt-loader-")
            || id.starts_with("1.20.1-forge-")
            || id.starts_with("neoforge-"))
}

fn checked<'a, L: Deserialize<'a>>(id: &str, json: &'a str) -> Option<Overlay<'a, L>> {
    if !json.trim_start().starts_with('{') {
        return None;
    }
    let overlay: Overlay<'a, L> = serde_json::from_str(json).ok()?;
    (overlay.id == id && overlay.kind == "release").then_some(overlay)
}

pub(super) fn identify<'a>(id: &str, json: &'a str) -> Option<(&'a str, Loader)> {
    if id.starts_with("fabric-loader-") || id.starts_with("quilt-loader-") {
        knot::identify(checked(id, json)?)
    } else {
        fml::identify(checked(id, json)?)
    }
}
