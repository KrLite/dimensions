use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::Duration,
};

use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use tempfile::NamedTempFile;
use ureq::{Body, http::HeaderValue};
use url::Url;

use crate::pack::{self, MAX_ARCHIVE, MIB, PackPage, PackProject, PackRelease, Request};

#[cfg(test)]
pub(crate) mod tests;

const LOADERS: [(u32, &str); 6] = [
    (1, "Forge"),
    (2, "Cauldron"),
    (3, "LiteLoader"),
    (4, "Fabric"),
    (5, "Quilt"),
    (6, "NeoForge"),
];

fn is_loader(tag: &str) -> bool {
    tag == "Rift" || LOADERS.iter().any(|&(_, name)| name == tag)
}

#[test]
fn cauldron_is_a_loader_not_a_game_version() {
    assert!(is_loader("Cauldron"));
    assert!(!is_loader("1.7.10"));
}

const KEY: &str = "DIMENSIONS_CURSEFORGE_API_KEY";
const INVALID: &str = "CurseForge returned invalid Minecraft content information";
const RESTRICTED: &str =
    "CurseForge has not authorized this download. Use the official CurseForge app.";
const MINECRAFT: u32 = 432;
const MOD: u32 = 6;
const MODPACK: u32 = 4471;
const RESOURCE_PACK: u32 = 12;
const SHADER: u32 = 6552;

fn class(kind: &str) -> Result<u32, String> {
    match kind {
        "mod" => Ok(MOD),
        "modpack" => Ok(MODPACK),
        "resourcepack" => Ok(RESOURCE_PACK),
        "shader" => Ok(SHADER),
        _ => Err("Unsupported CurseForge content type".into()),
    }
}

fn id(s: &str) -> Result<u32, String> {
    crate::loader_catalog::number(s)
        .filter(|_| !s.starts_with('0'))
        .ok_or_else(|| "Invalid CurseForge ID".into())
}

fn credential(value: Option<String>) -> Result<HeaderValue, String> {
    let mut key = value
        .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_graphic()))
        .and_then(|s| HeaderValue::from_str(&s).ok())
        .ok_or_else(|| format!("CurseForge requires an operator-provided {KEY}."))?;
    key.set_sensitive(true);
    Ok(key)
}

pub fn configured() -> bool {
    credential(std::env::var(KEY).ok()).is_ok()
}

type Api<'a> = dyn Fn(&str, Option<&Value>) -> Result<Body, String> + Sync + 'a;

fn api() -> Result<impl Fn(&str, Option<&Value>) -> Result<Body, String>, String> {
    let key = credential(std::env::var(KEY).ok())?;
    // Only this client receives the credential. No redirects, including to download hosts.
    Ok(move |path: &str, body: Option<&Value>| {
        crate::operation::checkpoint()?;
        crate::network::refresh()?;
        if crate::download::offline() {
            return Err("CurseForge catalog is unavailable offline".into());
        }
        let agent = pack::agent();
        let url = format!("https://api.curseforge.com/v1/{path}");
        let result = match body {
            Some(data) => agent
                .post(&url)
                .header("x-api-key", key.clone())
                .send_json(data),
            None => crate::network::catalog_get(|| {
                agent
                    .get(&url)
                    .header("x-api-key", key.clone())
                    .config()
                    .timeout_per_read(Some(Duration::from_secs(12)))
                    .timeout_global(Some(Duration::from_secs(25)))
                    .build()
                    .call()
            }),
        };
        match result {
            Ok(response) if response.status() == 200 => Ok(response.into_body()),
            Err(ureq::Error::StatusCode(401 | 403)) => Err(
                "CurseForge denied access. Check API authorization and distribution permissions."
                    .into(),
            ),
            Err(ureq::Error::StatusCode(404)) => Err(RESTRICTED.into()),
            Err(ureq::Error::StatusCode(429)) => {
                Err("CurseForge request limit reached. Try again later.".into())
            }
            Err(ureq::Error::StatusCode(code)) => {
                Err(format!("CurseForge request failed (HTTP {code})"))
            }
            Err(e) => Err(pack::request_error("CurseForge", e)),
            Ok(response) => Err(format!(
                "CurseForge request failed (HTTP {})",
                response.status()
            )),
        }
    })
}

#[derive(Deserialize)]
struct Response<T> {
    data: T,
    pagination: Option<Pagination>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Pagination {
    index: usize,
    result_count: Option<usize>,
    total_count: usize,
}

fn request<T: DeserializeOwned>(
    api: &Api<'_>,
    path: &str,
    body: Option<&Value>,
) -> Result<Response<T>, String> {
    crate::operation::checkpoint()?;
    crate::network::refresh()?;
    if crate::download::offline() {
        return Err("CurseForge catalog is unavailable offline".into());
    }
    if body.is_none() {
        return crate::network::catalog_response("CurseForge", INVALID, 16 * MIB, || {
            api(path, None)
        });
    }
    api(path, body)?
        .with_config()
        .limit(16 * MIB)
        .read_to_vec()
        .map_err(|e| format!("CurseForge response read failed: {e}"))
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|_| INVALID.into()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Project {
    id: u32,
    game_id: u32,
    class_id: Option<u32>,
    status: u32,
    is_available: bool,
    allow_mod_distribution: Option<bool>,
    name: String,
    summary: String,
    authors: Vec<Author>,
    links: Option<Links>,
    logo: Option<Logo>,
    download_count: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Logo {
    thumbnail_url: Option<String>,
    url: Option<String>,
}

#[derive(Deserialize)]
struct Author {
    name: String,
    url: Option<String>,
}
#[derive(Deserialize)]
struct Links {
    #[serde(rename = "websiteUrl")]
    website_url: Option<String>,
}
fn official(url: &str) -> bool {
    url.strip_prefix("https://")
        .and_then(|s| s.split_once('/'))
        .is_some_and(|(host, path)| {
            matches!(host, "www.curseforge.com" | "curseforge.com") && !path.is_empty()
        })
        && !url.contains('\\')
        && url.bytes().all(|b| b.is_ascii_graphic())
        && Url::parse(url).is_ok()
}

pub fn modpack_details(project: &str) -> Result<pack::Details, String> {
    details_with(&api()?, id(project)?)
}
fn details_with(api: &Api<'_>, project: u32) -> Result<pack::Details, String> {
    let p: Value = request(api, &format!("mods/{project}"), None)?.data;
    if p["gameId"] != MINECRAFT || p["classId"] != MODPACK || p["id"] != project {
        return Err(INVALID.into());
    }
    let mut details = pack::Details {
        body: request(api, &format!("mods/{project}/description"), None)?.data,
        links: vec![],
    };
    for (field, label) in [
        ("websiteUrl", "Website"),
        ("sourceUrl", "Source"),
        ("issuesUrl", "Issues"),
        ("wikiUrl", "Wiki"),
        ("discordUrl", "Discord"),
    ] {
        details.link(label, p["links"][field].as_str());
    }
    details.link("Donate", p["donateUrl"].as_str());
    Ok(details)
}
pub fn modpack_filters() -> Result<pack::PackOptions, String> {
    filters_with(&api()?)
}
fn filters_with(api: &Api<'_>) -> Result<pack::PackOptions, String> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Game {
        version_string: String,
        approved: bool,
    }
    #[derive(Deserialize)]
    struct Loader {
        r#type: u32,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Tag {
        id: u32,
        game_id: u32,
        class_id: Option<u32>,
        name: String,
    }
    let operation = crate::operation::capture();
    let network = crate::network::capture();
    let (games, rows, tags) = std::thread::scope(|scope| {
        let operation_games = operation.clone();
        let network_games = network.clone();
        let games = scope.spawn(move || {
            network_games.run(|| {
                operation_games.run(|| {
                    request::<Vec<Game>>(api, "minecraft/version?sortDescending=true", None)
                })
            })
        });
        let operation_tags = operation.clone();
        let network_tags = network.clone();
        let tags = scope.spawn(move || {
            network_tags.run(|| {
                operation_tags
                    .run(|| request::<Vec<Tag>>(api, "categories?gameId=432&classId=4471", None))
            })
        });
        let rows = request::<Vec<Loader>>(api, "minecraft/modloader", None);
        (games.join().unwrap(), rows, tags.join().unwrap())
    });
    let (games, rows, tags) = (games?.data, rows?.data, tags?.data);
    let versions = games
        .into_iter()
        .filter(|v| v.approved)
        .map(|v| pack::PackTag {
            id: v.version_string.clone(),
            name: v.version_string,
        })
        .collect();
    let loaders = LOADERS
        .into_iter()
        .filter(|(n, _)| rows.iter().any(|l| l.r#type == *n))
        .map(|(n, name)| pack::PackTag {
            id: n.to_string(),
            name: name.into(),
        })
        .collect();
    Ok(pack::PackOptions {
        loaders,
        versions,
        major_versions: vec![],
        categories: tags
            .into_iter()
            .filter(|t| {
                t.game_id == MINECRAFT
                    && t.class_id == Some(MODPACK)
                    && t.id != MODPACK
                    && t.id != 0
            })
            .map(|t| pack::PackTag {
                id: t.id.to_string(),
                name: t.name,
            })
            .collect(),
    })
}

pub fn search_modpacks_page(
    query: &str,
    offset: u32,
    sort: &str,
    filters: pack::Filters<'_>,
) -> Result<PackPage, String> {
    filtered_page(&api()?, MODPACK, query, offset, Some(sort), filters)
}

pub fn search_modpacks(
    query: &str,
    offset: u32,
    sort: &str,
    filters: pack::Filters<'_>,
) -> Result<Vec<PackProject>, String> {
    search_modpacks_page(query, offset, sort, filters).map(|page| page.projects)
}

impl Project {
    fn authorize(&self, project: u32) -> Result<u32, String> {
        if self.id != project || project == 0 || self.game_id != MINECRAFT {
            return Err(INVALID.into());
        }
        // Project isAvailable controls search visibility, not access to a pinned file.
        // Require Approved and still enforce the file-level permission and URL.
        if self.status != 4 || self.allow_mod_distribution == Some(false) {
            return Err(format!("Project {project}: {RESTRICTED}"));
        }
        self.class_id.ok_or_else(|| INVALID.into())
    }
}

pub fn search_page(kind: &str, query: &str, offset: u32) -> Result<PackPage, String> {
    search_page_with(&api()?, class(kind)?, query, offset)
}

pub fn search(kind: &str, query: &str, offset: u32) -> Result<Vec<PackProject>, String> {
    search_page(kind, query, offset).map(|page| page.projects)
}

fn search_page_with(
    api: &Api<'_>,
    class: u32,
    query: &str,
    offset: u32,
) -> Result<PackPage, String> {
    filtered_page(api, class, query, offset, None, pack::Filters::default())
}

#[cfg(test)]
fn search_with(
    api: &Api<'_>,
    class: u32,
    query: &str,
    offset: u32,
) -> Result<Vec<PackProject>, String> {
    search_page_with(api, class, query, offset).map(|page| page.projects)
}

#[cfg(test)]
fn filtered(
    api: &Api<'_>,
    class: u32,
    query: &str,
    offset: u32,
    sort: Option<&str>,
    filters: pack::Filters<'_>,
) -> Result<Vec<PackProject>, String> {
    filtered_page(api, class, query, offset, sort, filters).map(|page| page.projects)
}

fn filtered_page(
    api: &Api<'_>,
    class: u32,
    query: &str,
    offset: u32,
    sort: Option<&str>,
    filters: pack::Filters<'_>,
) -> Result<PackPage, String> {
    if offset >= 10_000 {
        return Ok(PackPage {
            projects: Vec::new(),
            next_offset: None,
        });
    }
    let size = 30.min(10_000 - offset);
    let mut params = url::form_urlencoded::Serializer::new(String::new());
    let pack::Filters {
        tags,
        loaders,
        versions,
        open_source,
    } = filters;
    if open_source
        || tags.len() > 10
        || versions.len() > 4
        || loaders.len() > 5
        || (!loaders.is_empty() && versions.is_empty())
    {
        return Err("Invalid CurseForge filters; choose a game version with a loader".into());
    }
    if !versions.is_empty() {
        params.append_pair("gameVersions", &json!(versions).to_string());
    }
    if !loaders.is_empty() {
        let ids = loaders
            .iter()
            .map(|s| id(s))
            .collect::<Result<Vec<_>, _>>()?;
        if ids.iter().any(|v| !(1..=6).contains(v)) {
            return Err(INVALID.into());
        }
        params.append_pair("modLoaderTypes", &json!(ids).to_string());
    }
    if let Some(sort) = sort {
        let n = [
            "featured",
            "popularity",
            "updated",
            "name",
            "author",
            "downloads",
            "category",
            "gameVersion",
        ]
        .iter()
        .position(|s| *s == sort)
        .ok_or("Invalid CurseForge sort")?
            + 1;
        params
            .append_pair("sortField", &n.to_string())
            .append_pair("sortOrder", "desc");
    }
    if !tags.is_empty() {
        let ids = tags.iter().map(|s| id(s)).collect::<Result<Vec<_>, _>>()?;
        params.append_pair("categoryIds", &json!(ids).to_string());
    }
    let params = params
        .append_pair("gameId", &MINECRAFT.to_string())
        .append_pair("classId", &class.to_string())
        .append_pair("searchFilter", query)
        .append_pair("index", &offset.to_string())
        .append_pair("pageSize", &size.to_string())
        .finish();
    let response: Response<Vec<Project>> = request(api, &format!("mods/search?{params}"), None)?;
    if response.data.len() > size as usize {
        return Err(INVALID.into());
    }
    let raw_count = u32::try_from(response.data.len()).map_err(|_| INVALID)?;
    let consumed = offset.checked_add(raw_count).ok_or(INVALID)?;
    if response.pagination.as_ref().is_some_and(|pagination| {
        pagination.index != offset as usize
            || pagination
                .result_count
                .is_some_and(|count| count != raw_count as usize)
    }) {
        return Err(INVALID.into());
    }
    let total = response
        .pagination
        .as_ref()
        .map(|pagination| pagination.total_count);
    let next_offset = (raw_count != 0
        && raw_count >= size
        && consumed < 10_000
        && total.is_none_or(|count| (consumed as usize) < count))
    .then_some(consumed);
    let mut seen = HashSet::new();
    let projects = response
        .data
        .into_iter()
        .filter(|p| {
            p.game_id == MINECRAFT
                && p.class_id == Some(class)
                && p.id != 0
                && p.is_available
                && seen.insert(p.id)
        })
        .take(size as usize)
        .map(|p| PackProject {
            project_url: p.links.and_then(|l| l.website_url).filter(|s| official(s)),
            author_url: p
                .authors
                .first()
                .and_then(|a| a.url.as_ref())
                .filter(|s| official(s))
                .cloned(),
            icon_url: p.logo.and_then(|logo| {
                logo.thumbnail_url
                    .filter(|u| allowed(u))
                    .or_else(|| logo.url.filter(|u| allowed(u)))
            }),
            id: p.id.to_string(),
            title: p.name,
            description: p.summary,
            author: p
                .authors
                .into_iter()
                .next()
                .map(|a| a.name)
                .unwrap_or_default(),
            downloads: p.download_count,
        })
        .collect();
    Ok(PackPage {
        projects,
        next_offset,
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Record {
    #[serde(default)]
    release_type: u32,
    id: u32,
    mod_id: u32,
    game_id: u32,
    is_available: bool,
    is_server_pack: Option<bool>,
    is_early_access_content: Option<bool>,
    file_status: u32,
    file_name: String,
    display_name: String,
    game_versions: Vec<String>,
    file_length: u64,
    hashes: Vec<Hash>,
    download_url: Option<String>,
}

#[derive(Deserialize)]
struct Hash {
    algo: u32,
    value: String,
}

pub(crate) fn allowed(url: &str) -> bool {
    let Some((host, path)) = url.strip_prefix("https://").and_then(|s| s.split_once('/')) else {
        return false;
    };
    matches!(
        host,
        "mediafilez.forgecdn.net" | "media.forgecdn.net" | "edge.forgecdn.net"
    ) && !path.is_empty()
        && !url.contains(['\\', '#'])
        && url.bytes().all(|b| b.is_ascii_graphic())
        && Url::parse(url).is_ok()
}

impl Record {
    fn authorize(&self, project: u32, file: u32, class: u32) -> Result<&str, String> {
        if self.id != file || file == 0 || self.mod_id != project || self.game_id != MINECRAFT {
            return Err(INVALID.into());
        }
        if !self.is_available
            || !matches!(self.file_status, 4 | 10)
            || self.is_early_access_content == Some(true)
            || self.download_url.as_deref().is_none_or(str::is_empty)
        {
            return Err(format!("File {project}/{file}: {RESTRICTED}"));
        }
        let (suffix, limit) = match class {
            MOD => (".jar", 256 * MIB),
            MODPACK => (".zip", MAX_ARCHIVE),
            RESOURCE_PACK | SHADER => (".zip", 1024 * MIB),
            _ => return Err(INVALID.into()),
        };
        let mut hashes = self.hashes.iter().filter(|h| h.algo == 1);
        let hash = hashes.next().ok_or(INVALID)?;
        if self.is_server_pack == Some(true)
            || !self.file_name.ends_with(suffix)
            || self.file_name.starts_with('.')
            || pack::validate_path(&self.file_name, 1).is_err()
            || !(1..=limit).contains(&self.file_length)
            || !pack::hex(&hash.value, 40)
            || hashes.next().is_some()
            || !self.download_url.as_deref().is_some_and(allowed)
        {
            return Err(INVALID.into());
        }
        Ok(&hash.value)
    }

    fn artifact(self, project: u32, file: u32, class: u32) -> Result<Artifact, String> {
        let sha1 = self.authorize(project, file, class)?.to_ascii_lowercase();
        Ok(Artifact {
            path: self.file_name,
            size: self.file_length,
            sha1,
            url: self.download_url.ok_or(RESTRICTED)?,
        })
    }
}

fn require_project(api: &Api<'_>, class: u32, project: u32) -> Result<(), String> {
    let record: Project = request(api, &format!("mods/{project}"), None)?.data;
    if record.authorize(project)? != class {
        return Err(INVALID.into());
    }
    Ok(())
}

pub fn releases(kind: &str, project: &str) -> Result<Vec<PackRelease>, String> {
    releases_with(&api()?, class(kind)?, id(project)?)
}

fn releases_with(api: &Api<'_>, class: u32, project: u32) -> Result<Vec<PackRelease>, String> {
    require_project(api, class, project)?;
    let mut index = 0;
    let mut releases = Vec::new();
    let mut seen = HashSet::new();
    let mut blocked = None;
    let load = |at| {
        request::<Vec<Record>>(
            api,
            &format!("mods/{project}/files?index={at}&pageSize=50"),
            None,
        )
    };
    let operation = crate::operation::capture();
    let network = crate::network::capture();
    let mut next = None;
    let mut count_hint = 0;
    loop {
        let page = if let Some(prefetched) = next.take() {
            prefetched?
        } else if index + 50 < count_hint && index <= 9900 {
            // At most two authorized pages in flight. Consume in provider order.
            std::thread::scope(|scope| {
                let operation = operation.clone();
                let network = network.clone();
                let second =
                    scope.spawn(move || network.run(|| operation.run(|| load(index + 50))));
                let first = load(index);
                next = Some(second.join().unwrap());
                first
            })?
        } else {
            load(index)?
        };
        if page.data.len() > 50
            || page.pagination.as_ref().is_some_and(|p| {
                p.index != index || p.result_count.is_some_and(|count| count != page.data.len())
            })
        {
            return Err(INVALID.into());
        }
        let count = page.data.len();
        for row in page.data {
            if row.is_server_pack == Some(true) {
                continue;
            }
            if let Err(error) = row.authorize(project, row.id, class) {
                blocked = Some(error);
                continue;
            }
            if !seen.insert(row.id) {
                continue;
            }
            let (loaders, games) = row.game_versions.into_iter().partition(|v| is_loader(v));
            releases.push(PackRelease {
                release_type: match row.release_type {
                    1 => "release",
                    2 => "beta",
                    3 => "alpha",
                    _ => "",
                }
                .into(),
                id: row.id.to_string(),
                name: row.display_name,
                number: row.file_name,
                games,
                loaders,
            });
        }
        index += count;
        count_hint = page.pagination.map_or(0, |p| p.total_count);
        if count < 50 || index > 9950 || index >= count_hint {
            break;
        }
    }
    if releases.is_empty()
        && let Some(error) = blocked
    {
        return Err(error);
    }
    Ok(releases)
}

pub fn fetch(cache: &Path, kind: &str, project: &str, version: &str) -> Result<PathBuf, String> {
    fetch_with(
        &api()?,
        &|url| pack::client("CurseForge")(url),
        cache,
        class(kind)?,
        id(project)?,
        id(version)?,
    )
}

fn fetch_with(
    api: &Api<'_>,
    get: &Request<'_>,
    cache: &Path,
    class: u32,
    project: u32,
    file: u32,
) -> Result<PathBuf, String> {
    require_project(api, class, project)?;
    let record: Record = request(api, &format!("mods/{project}/files/{file}"), None)?.data;
    let artifact = record.artifact(project, file, class)?;
    artifact
        .cache(cache, get, class == MODPACK)
        .map_err(|e| e.to_string())
}

pub(crate) struct Artifact {
    path: String,
    size: u64,
    sha1: String,
    url: String,
}

impl Artifact {
    fn verify(
        &self,
        input: impl Read,
        mut output: impl Write,
        cancel: &AtomicBool,
    ) -> io::Result<()> {
        let mut hash = Sha1::new();
        pack::transfer(input, self.size, cancel, |chunk| {
            crate::operation::checkpoint()
                .map_err(|e| io::Error::new(io::ErrorKind::Interrupted, e))?;
            hash.update(chunk);
            output.write_all(chunk)
        })?;
        if format!("{:x}", hash.finalize()) != self.sha1 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "CurseForge SHA-1 checksum mismatch",
            ));
        }
        Ok(())
    }

    fn cache(&self, cache: &Path, get: &Request<'_>, modpack: bool) -> io::Result<PathBuf> {
        let verify = |input: &mut dyn Read, output: &mut dyn Write| -> io::Result<()> {
            let cancel = AtomicBool::new(false);
            if !modpack {
                return self.verify(input, output, &cancel);
            }
            let mut bytes = Vec::with_capacity(self.size as usize);
            self.verify(input, &mut bytes, &cancel)?;
            pack::check_curseforge(&bytes)?;
            output.write_all(&bytes)
        };
        pack::directory(cache)?;
        let folder = cache.join("curseforge");
        pack::directory(&folder)?;
        let folder = folder.join(&self.sha1);
        pack::directory(&folder)?;
        let path = folder.join(&self.path);
        match path.symlink_metadata() {
            Ok(meta) if meta.is_file() => {
                verify(&mut File::open(&path)?, &mut io::sink())?;
                crate::operation::commit()
                    .map_err(|e| io::Error::new(io::ErrorKind::Interrupted, e))?;
            }
            Ok(_) => return Err(io::Error::other("Unsafe CurseForge cache entry")),
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                let mut staged = NamedTempFile::new_in(folder)?;
                crate::operation::checkpoint()
                    .map_err(|e| io::Error::new(io::ErrorKind::Interrupted, e))?;
                crate::network::refresh().map_err(io::Error::other)?;
                if crate::download::offline() {
                    return Err(io::Error::other("CurseForge downloads are offline"));
                }
                let body = get(&self.url).map_err(io::Error::other)?;
                verify(&mut body.into_reader(), &mut staged)?;
                crate::operation::commit()
                    .map_err(|e| io::Error::new(io::ErrorKind::Interrupted, e))?;
                staged.persist_noclobber(&path).map_err(|e| e.error)?;
            }
            Err(e) => return Err(e),
        }
        Ok(path)
    }
}

impl pack::Payload for Artifact {
    fn path(&self) -> &str {
        &self.path
    }
    fn size(&self) -> u64 {
        self.size
    }
    fn key(&self) -> String {
        self.sha1.clone()
    }
    fn urls(&self) -> &[String] {
        std::slice::from_ref(&self.url)
    }
    fn verify(&self, input: impl Read, output: impl Write, cancel: &AtomicBool) -> io::Result<()> {
        self.verify(input, output, cancel)
    }
}

#[derive(Deserialize)]
pub(crate) struct Reference {
    #[serde(rename = "projectID")]
    pub project: u32,
    #[serde(rename = "fileID")]
    pub file: u32,
    pub required: bool,
}

impl Reference {
    pub fn label(&self) -> String {
        format!("CurseForge {}/{}", self.project, self.file)
    }
}

pub(crate) fn resolve(files: &[Reference], cancel: &AtomicBool) -> Result<Vec<Artifact>, String> {
    if files.is_empty() {
        return Ok(Vec::new());
    }
    resolve_with(&api()?, files, cancel)
}

fn resolve_with(
    api: &Api<'_>,
    files: &[Reference],
    cancel: &AtomicBool,
) -> Result<Vec<Artifact>, String> {
    let mut artifacts = Vec::with_capacity(files.len());
    for batch in files.chunks(50) {
        pack::check(cancel).map_err(|e| e.to_string())?;
        let projects = json!({"modIds": batch.iter().map(|f| f.project).collect::<Vec<_>>()});
        let data: Vec<Project> = request(api, "mods", Some(&projects))?.data;
        let mut classes = HashMap::new();
        for p in data {
            if classes.insert(p.id, p.authorize(p.id)?).is_some() {
                return Err(INVALID.into());
            }
        }
        pack::check(cancel).map_err(|e| e.to_string())?;
        let ids = json!({"fileIds": batch.iter().map(|f| f.file).collect::<Vec<_>>()});
        let data: Vec<Record> = request(api, "mods/files", Some(&ids))?.data;
        let mut records = HashMap::new();
        for row in data {
            if records.insert(row.id, row).is_some() {
                return Err(INVALID.into());
            }
        }
        for reference in batch {
            let missing = || format!("{}: {RESTRICTED}", reference.label());
            let class = classes.remove(&reference.project).ok_or_else(missing)?;
            let folder = match class {
                MOD => "mods",
                RESOURCE_PACK => "resourcepacks",
                SHADER => "shaderpacks",
                _ => return Err("Unsupported project in CurseForge modpack".into()),
            };
            let row = records.remove(&reference.file).ok_or_else(missing)?;
            let mut artifact = row.artifact(reference.project, reference.file, class)?;
            artifact.path = format!("{folder}/{}", artifact.path);
            artifacts.push(artifact);
        }
        if !classes.is_empty() || !records.is_empty() {
            return Err(INVALID.into());
        }
    }
    Ok(artifacts)
}
