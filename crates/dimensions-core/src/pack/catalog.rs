use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
    time::Duration,
};

use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha256, Sha512};
use tempfile::NamedTempFile;
use url::Url;

use super::{MAX_ARCHIVE, MIB, Request, allowed, client, directory, hex, transfer, validate_path};

mod content;
use content::Content;
pub use content::{content_releases, fetch_content, search_content, search_content_page};

const INVALID: &str = "Modrinth returned invalid pack information";
const OFFLINE: &str = "Modrinth catalog is unavailable offline";
const FRESH: Duration = Duration::from_secs(15 * 60);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackProject {
    pub project_url: Option<String>,
    pub author_url: Option<String>,
    pub icon_url: Option<String>,
    pub id: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackPage {
    pub projects: Vec<PackProject>,
    pub next_offset: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PackRelease {
    pub release_type: String,
    pub id: String,
    pub name: String,
    pub number: String,
    pub games: Vec<String>,
    pub loaders: Vec<String>,
}

pub struct PackTag {
    pub id: String,
    pub name: String,
}

fn slug(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 128
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_'))
}

pub struct PackOptions {
    pub categories: Vec<PackTag>,
    pub loaders: Vec<PackTag>,
    pub versions: Vec<PackTag>,
    pub major_versions: Vec<String>,
}
#[derive(Default)]
pub struct Filters<'a> {
    pub tags: &'a [String],
    pub loaders: &'a [String],
    pub versions: &'a [String],
    pub open_source: bool,
}

#[derive(Default)]
pub struct Details {
    pub body: String,
    pub links: Vec<(String, String)>,
}
impl Details {
    pub(crate) fn link(&mut self, label: &str, url: Option<&str>) {
        let Some(raw) = url else { return };
        let Ok(url) = Url::parse(raw) else { return };
        if url.scheme() == "https"
            && url.username().is_empty()
            && url.password().is_none()
            && url.domain().is_some_and(|d| {
                d.contains('.') && !d.ends_with(".localhost") && !d.ends_with(".local")
            })
            && !raw.contains(['\\', '\n', '\r'])
            && !self.links.iter().any(|(_, v)| v == url.as_str())
        {
            self.links.push((label.to_owned(), url.into()));
        }
    }
}
pub fn modpack_details(project: &str) -> Result<Details, String> {
    if !valid_id(project) {
        return Err(INVALID.into());
    }
    let p: serde_json::Value = api(
        &|url| client("Modrinth")(url),
        &format!("project/{project}"),
        &[],
    )?;
    if p["id"] != project || p["project_type"] != "modpack" {
        return Err(INVALID.into());
    }
    let mut details = Details {
        body: p["body"].as_str().ok_or(INVALID)?.into(),
        links: vec![],
    };
    for (field, label) in [
        ("source_url", "Source"),
        ("issues_url", "Issues"),
        ("wiki_url", "Wiki"),
        ("discord_url", "Discord"),
    ] {
        details.link(label, p[field].as_str());
    }
    for donation in p["donation_urls"].as_array().into_iter().flatten() {
        details.link(
            donation["platform"].as_str().unwrap_or("Donate"),
            donation["url"].as_str(),
        );
    }
    Ok(details)
}

pub fn modpack_filters() -> Result<PackOptions, String> {
    let request = |url: &str| client("Modrinth")(url);
    #[derive(Deserialize)]
    struct Loader {
        name: String,
        supported_project_types: Vec<String>,
    }
    #[derive(Deserialize)]
    struct Game {
        version: String,
        major: bool,
    }
    #[derive(Deserialize)]
    struct Tag {
        project_type: String,
        name: String,
    }
    let operation = crate::operation::capture();
    let network = crate::network::capture();
    let (all, games, tags) = std::thread::scope(|scope| {
        let operation_games = operation.clone();
        let network_games = network.clone();
        let games = scope.spawn(move || {
            network_games
                .run(|| operation_games.run(|| api::<Vec<Game>>(&request, "tag/game_version", &[])))
        });
        let operation_tags = operation.clone();
        let network_tags = network.clone();
        let tags = scope.spawn(move || {
            network_tags
                .run(|| operation_tags.run(|| api::<Vec<Tag>>(&request, "tag/category", &[])))
        });
        let loaders = api::<Vec<Loader>>(&request, "tag/loader", &[]);
        (loaders, games.join().unwrap(), tags.join().unwrap())
    });
    let (all, games, tags) = (all?, games?, tags?);
    let loaders = all
        .into_iter()
        .filter(|l| l.supported_project_types.iter().any(|v| v == "modpack"))
        .map(|l| PackTag {
            id: l.name.clone(),
            name: l.name,
        })
        .collect();
    let major_versions = games
        .iter()
        .filter(|v| v.major)
        .map(|v| v.version.clone())
        .collect();
    let versions = games
        .into_iter()
        .map(|v| PackTag {
            id: v.version.clone(),
            name: v.version,
        })
        .collect();
    Ok(PackOptions {
        loaders,
        versions,
        major_versions,
        categories: tags
            .into_iter()
            .filter(|t| t.project_type == "modpack" && slug(&t.name))
            .map(|t| PackTag {
                name: t.name.replace('-', " "),
                id: t.name,
            })
            .collect(),
    })
}

pub fn search_modpacks_page(
    query: &str,
    offset: u32,
    sort: &str,
    filters: Filters<'_>,
) -> Result<PackPage, String> {
    filtered_page(
        &|url| client("Modrinth")(url),
        None,
        query,
        offset,
        sort,
        filters,
    )
}

pub fn search_modpacks(
    query: &str,
    offset: u32,
    sort: &str,
    filters: Filters<'_>,
) -> Result<Vec<PackProject>, String> {
    search_modpacks_page(query, offset, sort, filters).map(|page| page.projects)
}

pub fn releases(project: &str) -> Result<Vec<PackRelease>, String> {
    releases_with(&|url| client("Modrinth")(url), None, project)
}

pub fn fetch(cache: &Path, project: &str, version: &str) -> Result<PathBuf, String> {
    fetch_with(
        &|url| client("Modrinth")(url),
        None,
        cache,
        project,
        version,
    )
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn cache_path(url: &str) -> Option<PathBuf> {
    let root = crate::network::data_root()?;
    let name = format!("{:x}.json", Sha256::digest(url.as_bytes()));
    Some(
        root.join("runtime")
            .join("catalog")
            .join("modrinth")
            .join(name),
    )
}

fn read_cached<T: DeserializeOwned>(path: &Path, offline: bool) -> Option<T> {
    let metadata = path.symlink_metadata().ok()?;
    if !metadata.is_file() || metadata.len() == 0 || metadata.len() > 8 * MIB {
        return None;
    }
    if !offline
        && !metadata
            .modified()
            .ok()
            .and_then(|modified| modified.elapsed().ok())
            .is_some_and(|age| age <= FRESH)
    {
        return None;
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)
        .ok()?
        .take(8 * MIB + 1)
        .read_to_end(&mut bytes)
        .ok()?;
    if bytes.len() as u64 > 8 * MIB {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

fn write_cached(path: &Path, bytes: &[u8]) {
    let Some(parent) = path.parent() else { return };
    if directory(parent).is_err()
        || path
            .symlink_metadata()
            .is_ok_and(|metadata| !metadata.is_file())
    {
        return;
    }
    let Ok(mut staged) = NamedTempFile::new_in(parent) else {
        return;
    };
    if staged.write_all(bytes).is_ok() && staged.as_file().sync_all().is_ok() {
        let _ = staged.persist(path);
    }
}

fn api<T: DeserializeOwned>(
    request: &Request<'_>,
    path: &str,
    params: &[(&str, &str)],
) -> Result<T, String> {
    api_with_cache(request, path, params, true)
}

fn api_with_cache<T: DeserializeOwned>(
    request: &Request<'_>,
    path: &str,
    params: &[(&str, &str)],
    browse: bool,
) -> Result<T, String> {
    crate::operation::checkpoint()?;
    crate::network::refresh()?;
    let mut url = Url::parse("https://api.modrinth.com/v2/").unwrap();
    url.path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .extend(path.split('/'));
    if !params.is_empty() {
        url.query_pairs_mut().extend_pairs(params);
    }
    let cache = browse.then(|| cache_path(url.as_str())).flatten();
    let offline = crate::download::offline();
    if let Some(value) = cache.as_deref().and_then(|path| read_cached(path, offline)) {
        return Ok(value);
    }
    if offline {
        return Err(OFFLINE.into());
    }
    crate::operation::checkpoint()?;
    crate::network::refresh()?;
    if crate::download::offline() {
        return Err(OFFLINE.into());
    }
    let bytes = request(url.as_str())?
        .with_config()
        .limit(8 * MIB)
        .read_to_vec()
        .map_err(|e| format!("Modrinth response read failed: {e}"))?;
    let value = serde_json::from_slice(&bytes).map_err(|_| INVALID.to_owned())?;
    if let Some(path) = cache {
        write_cached(&path, &bytes);
    }
    Ok(value)
}

fn search_page_with(
    request: &Request<'_>,
    content: Option<Content<'_>>,
    query: &str,
    offset: u32,
) -> Result<PackPage, String> {
    filtered_page(
        request,
        content,
        query,
        offset,
        "relevance",
        Filters::default(),
    )
}

#[cfg(test)]
fn search_with(
    request: &Request<'_>,
    content: Option<Content<'_>>,
    query: &str,
    offset: u32,
) -> Result<Vec<PackProject>, String> {
    search_page_with(request, content, query, offset).map(|page| page.projects)
}

#[cfg(test)]
fn filtered(
    request: &Request<'_>,
    content: Option<Content<'_>>,
    query: &str,
    offset: u32,
    sort: &str,
    filters: Filters<'_>,
) -> Result<Vec<PackProject>, String> {
    filtered_page(request, content, query, offset, sort, filters).map(|page| page.projects)
}

fn filtered_page(
    request: &Request<'_>,
    content: Option<Content<'_>>,
    query: &str,
    offset: u32,
    sort: &str,
    filters: Filters<'_>,
) -> Result<PackPage, String> {
    if !matches!(
        sort,
        "relevance" | "downloads" | "follows" | "newest" | "updated"
    ) || !filters.tags.iter().chain(filters.loaders).all(|t| slug(t))
        || filters
            .versions
            .iter()
            .any(|v| v.is_empty() || v.contains([':', '\n', '\r']))
    {
        return Err("Invalid Modrinth filter".into());
    }
    #[derive(Deserialize)]
    struct Results {
        hits: Vec<Hit>,
        offset: Option<u32>,
        limit: Option<u32>,
        total_hits: Option<u32>,
    }
    #[derive(Deserialize)]
    struct Hit {
        slug: Option<String>,
        author_id: Option<String>,
        organization_id: Option<String>,
        organization: Option<String>,
        icon_url: Option<String>,
        project_type: String,
        project_id: String,
        #[serde(default)]
        categories: Vec<String>,
        #[serde(default)]
        versions: Vec<String>,
        title: String,
        description: String,
        author: String,
        downloads: u64,
    }

    let facets = content.map(Content::facets).unwrap_or_else(|| {
        let mut clauses = vec![vec!["project_type:modpack".to_owned()]];
        clauses.extend(
            filters
                .tags
                .iter()
                .map(|tag| vec![format!("categories:{tag}")]),
        );
        for (field, values) in [
            ("categories", filters.loaders),
            ("versions", filters.versions),
        ] {
            if !values.is_empty() {
                clauses.push(values.iter().map(|v| format!("{field}:{v}")).collect());
            }
        }
        if filters.open_source {
            clauses.push(vec!["open_source:true".into()]);
        }
        serde_json::to_string(&clauses).unwrap()
    });
    let results: Results = api(
        request,
        "search",
        &[
            ("query", query),
            ("facets", &facets),
            ("index", sort),
            ("offset", &offset.to_string()),
            ("limit", "30"),
        ],
    )?;
    if results.offset.is_some_and(|reported| reported != offset)
        || results.limit.is_some_and(|reported| reported > 30)
    {
        return Err(INVALID.into());
    }
    let raw_count = u32::try_from(results.hits.len()).map_err(|_| INVALID)?;
    let consumed = offset.checked_add(raw_count).ok_or(INVALID)?;
    let page_size = results.limit.unwrap_or(30);
    let next_offset = (raw_count != 0
        && raw_count >= page_size
        && results.total_hits.is_none_or(|total| consumed < total))
    .then_some(consumed);
    let mut projects = Vec::new();
    for hit in results.hits {
        let compatible = match content {
            Some(c) => c.matches_project(&hit.project_type, &hit.categories, &hit.versions),
            None => hit.project_type == "modpack",
        };
        if compatible
            && valid_id(&hit.project_id)
            && !projects
                .iter()
                .any(|p: &PackProject| p.id == hit.project_id)
        {
            projects.push(PackProject {
                project_url: hit
                    .slug
                    .filter(|s| slug(s))
                    .map(|s| format!("https://modrinth.com/{}/{s}", hit.project_type)),
                author_url: match hit.organization_id {
                    Some(id) => {
                        valid_id(&id).then(|| format!("https://modrinth.com/organization/{id}"))
                    }
                    None => hit
                        .author_id
                        .filter(|s| valid_id(s))
                        .map(|s| format!("https://modrinth.com/user/{s}")),
                },
                icon_url: hit.icon_url.filter(|url| allowed(url)),
                id: hit.project_id,
                title: hit.title,
                description: hit.description,
                author: hit.organization.unwrap_or(hit.author),
                downloads: hit.downloads,
            });
            if projects.len() == 30 {
                break;
            }
        }
    }
    Ok(PackPage {
        projects,
        next_offset,
    })
}

#[derive(Deserialize)]
struct Version {
    #[serde(default)]
    version_type: String,
    id: String,
    project_id: String,
    status: String,
    name: String,
    version_number: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
    files: Vec<Archive>,
}

#[derive(Deserialize)]
struct Archive {
    filename: String,
    file_type: Option<String>,
    primary: bool,
    url: String,
    size: u64,
    hashes: Hashes,
}

#[derive(Deserialize)]
struct Hashes {
    sha512: String,
}

impl Version {
    fn archive(&self, project: &str, content: Option<Content<'_>>) -> Option<&Archive> {
        if self.project_id != project
            || !valid_id(&self.id)
            || !matches!(self.status.as_str(), "listed" | "unlisted")
        {
            return None;
        }
        if content.is_some_and(|c| !c.compatible(self)) {
            return None;
        }
        // For content, select the primary file before checking its extension:
        // a secondary ZIP attached to a mod can be a different kind of pack.
        let packs = self
            .files
            .iter()
            .filter(|f| content.is_some() || f.filename.ends_with(".mrpack"));
        let primary = packs.clone().any(|f| f.primary);
        let mut candidates = packs.filter(|f| f.primary == primary);
        let file = candidates.next()?;
        if candidates.next().is_some() {
            return None;
        }
        let limit = if content.is_some() {
            if file.file_type.is_some()
                || !file.filename.ends_with(".zip")
                || file.filename.len() + ".disabled".len() > 255
            {
                return None;
            }
            1024 * MIB
        } else {
            MAX_ARCHIVE
        };
        if file.size == 0 || file.size > limit {
            return None;
        }
        let leaf = file.url.strip_prefix(&format!(
            "https://cdn.modrinth.com/data/{project}/versions/{}/",
            self.id
        ))?;
        (hex(&file.hashes.sha512, 128)
            && !file.filename.starts_with('.')
            && !file.filename.contains('%')
            && validate_path(&file.filename, 1).is_ok()
            && allowed(&file.url)
            && matches_filename(leaf, &file.filename))
        .then_some(file)
    }
}

// Compare the raw path before URL normalization. A literal '+' isn't a space here.
fn matches_filename(mut encoded: &str, filename: &str) -> bool {
    for byte in filename.bytes() {
        if let Some(rest) = encoded.strip_prefix('%') {
            let Some(pair) = rest.get(..2) else {
                return false;
            };
            if !hex(pair, 2) || u8::from_str_radix(pair, 16) != Ok(byte) {
                return false;
            }
            encoded = &rest[2..];
        } else if encoded.as_bytes().first() == Some(&byte) {
            encoded = &encoded[1..];
        } else {
            return false;
        }
    }
    encoded.is_empty()
}

fn releases_with(
    request: &Request<'_>,
    content: Option<Content<'_>>,
    project: &str,
) -> Result<Vec<PackRelease>, String> {
    if !valid_id(project) {
        return Err(INVALID.into());
    }
    let path = format!("project/{project}/version");
    let versions: Vec<Version> = match content {
        Some(c) => {
            c.require_project(request, project)?;
            c.versions(request, &path)?
        }
        None => api(request, &path, &[("include_changelog", "false")])?,
    };
    Ok(versions
        .into_iter()
        .filter(|v| v.archive(project, content).is_some())
        .map(|v| PackRelease {
            release_type: v.version_type,
            id: v.id,
            name: v.name,
            number: v.version_number,
            games: v.game_versions,
            loaders: v.loaders,
        })
        .collect())
}

fn fetch_with(
    request: &Request<'_>,
    content: Option<Content<'_>>,
    cache: &Path,
    project: &str,
    version: &str,
) -> Result<PathBuf, String> {
    if !valid_id(project) || !valid_id(version) {
        return Err(INVALID.into());
    }
    if let Some(c) = content {
        c.require_project(request, project)?;
    }
    // A browse cache is not authority to retrieve a file. Re-read exact file
    // metadata online before trusting its URL, size, and digest.
    let record: Version = api_with_cache(request, &format!("version/{version}"), &[], false)?;
    if record.id != version {
        return Err(INVALID.into());
    }
    let file = record.archive(project, content).ok_or(INVALID)?;
    match content {
        Some(c) => c.cache(request, cache, file),
        None => file.cache(request, cache),
    }
    .map_err(|e| e.to_string())
}

impl Archive {
    fn verify(&self, input: impl Read, mut output: impl Write) -> io::Result<()> {
        let mut hash = Sha512::new();
        transfer(input, self.size, &AtomicBool::new(false), |chunk| {
            crate::operation::checkpoint()
                .map_err(|e| io::Error::new(io::ErrorKind::Interrupted, e))?;
            hash.update(chunk);
            output.write_all(chunk)
        })?;
        if !self
            .hashes
            .sha512
            .eq_ignore_ascii_case(&format!("{:x}", hash.finalize()))
        {
            return Err(io::Error::other("Pack archive checksum mismatch"));
        }
        Ok(())
    }

    fn cache(&self, request: &Request<'_>, cache: &Path) -> io::Result<PathBuf> {
        directory(cache)?;
        let packs = cache.join("packs");
        directory(&packs)?;
        let path = packs.join(format!(
            "{}.mrpack",
            self.hashes.sha512.to_ascii_lowercase()
        ));
        match path.symlink_metadata() {
            Ok(meta) => {
                if !meta.is_file() {
                    return Err(io::Error::other("Unsafe cached modpack"));
                }
                if meta.len() == self.size && self.verify(File::open(&path)?, io::sink()).is_ok() {
                    crate::operation::commit()
                        .map_err(|e| io::Error::new(io::ErrorKind::Interrupted, e))?;
                    return Ok(path);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
        crate::operation::checkpoint()
            .map_err(|e| io::Error::new(io::ErrorKind::Interrupted, e))?;
        crate::network::refresh().map_err(io::Error::other)?;
        if crate::download::offline() {
            return Err(io::Error::other(OFFLINE));
        }
        let body = request(&self.url).map_err(io::Error::other)?;
        let mut staged = NamedTempFile::new_in(packs)?;
        self.verify(body.into_reader(), &mut staged)?;
        crate::operation::commit().map_err(|e| io::Error::new(io::ErrorKind::Interrupted, e))?;
        staged.persist(&path).map_err(|e| e.error)?;
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use std::{cell::Cell, fs};
    use ureq::Body;

    const API: &str = "https://api.modrinth.com/v2/version/V1";
    const CDN: &str = "https://cdn.modrinth.com/data/P1/versions/V1/Snow%20%2B+Ice.mrpack";

    fn record() -> Value {
        json!({
            "id": "V1", "project_id": "P1", "status": "listed",
            "name": "Winter", "version_number": "1.2.3",
            "game_versions": ["1.21.1", "1.21.2"], "loaders": ["fabric", "quilt"],
            "version_type":"beta",
            "files": [{
                "filename": "Snow ++Ice.mrpack", "url": CDN, "primary": true,
                "size": 3, "hashes": {"sha512": format!("{:X}", Sha512::digest(b"abc"))}
            }]
        })
    }

    fn body(value: &Value) -> Body {
        Body::builder().data(value.to_string().as_bytes())
    }

    #[test]
    fn search_encodes_query_and_offset_and_returns_only_distinct_packs() {
        let request = |url: &str| {
            let url = Url::parse(url).unwrap();
            assert_eq!(
                &url[..url::Position::AfterPath],
                "https://api.modrinth.com/v2/search"
            );
            let params: std::collections::HashMap<_, _> = url.query_pairs().collect();
            assert_eq!(params["query"], "A+B &offset=0 #雪");
            assert_eq!(params["offset"], "60");
            assert_eq!(params["facets"], r#"[["project_type:modpack"]]"#);
            let hit = |kind, id| {
                json!({
                    "project_type": kind, "project_id": id, "title": "Winter",
                    "icon_url": "https://cdn.modrinth.com/data/P1/icon.png",
                    "description": "Snow", "author": "Ice", "downloads": 5_000_000_000_u64
                })
            };
            Ok(body(
                &json!({"hits": [hit("mod", "M1"), hit("modpack", "../x"),
                hit("modpack", "P1"), hit("modpack", "P1")]}),
            ))
        };
        assert_eq!(
            search_with(&request, None, "A+B &offset=0 #雪", 60).unwrap(),
            [PackProject {
                project_url: None,
                author_url: None,
                icon_url: Some("https://cdn.modrinth.com/data/P1/icon.png".into()),
                id: "P1".into(),
                title: "Winter".into(),
                description: "Snow".into(),
                author: "Ice".into(),
                downloads: 5_000_000_000,
            }]
        );
    }

    #[test]
    fn page_cursor_counts_raw_rows_before_filtering() {
        let hits = (0..30)
            .map(|n| {
                json!({
                    "project_type": "mod",
                    "project_id": format!("M{n}"),
                    "title": "Wrong kind",
                    "description": "",
                    "author": "A",
                    "downloads": 1
                })
            })
            .collect::<Vec<_>>();
        let page = search_page_with(
            &|_| {
                Ok(body(&json!({
                    "hits": hits,
                    "offset": 0,
                    "limit": 30,
                    "total_hits": 31
                })))
            },
            None,
            "",
            0,
        )
        .unwrap();
        assert!(page.projects.is_empty());
        assert_eq!(page.next_offset, Some(30));

        let page = search_page_with(
            &|_| {
                Ok(body(&json!({
                    "hits": [
                        {"project_type":"modpack","project_id":"P1","title":"One","description":"","author":"A","downloads":1},
                        {"project_type":"modpack","project_id":"P2","title":"Two","description":"","author":"A","downloads":1}
                    ],
                    "offset": 30,
                    "limit": 30,
                    "total_hits": 32
                })))
            },
            None,
            "",
            30,
        )
        .unwrap();
        assert_eq!(page.projects.len(), 2);
        assert_eq!(page.next_offset, None);
    }

    #[test]
    fn offline_catalog_cache_is_root_scoped_and_never_requests() {
        let first = tempfile::tempdir().unwrap();
        let second = tempfile::tempdir().unwrap();
        let requests = Cell::new(0);
        let request = |_: &str| {
            requests.set(requests.get() + 1);
            Ok(body(
                &json!({"id":"P1","project_type":"modpack","body":"cached public body","donation_urls":[]}),
            ))
        };
        crate::network::with_settings(first.path(), || {
            let row: Value = api(&request, "project/P1", &[])?;
            assert_eq!(row["body"], "cached public body");
            let _: Value = api(&request, "project/P1", &[])?;
            let releases_request = |_: &str| {
                requests.set(requests.get() + 1);
                Ok(body(&json!([record()])))
            };
            assert_eq!(releases_with(&releases_request, None, "P1")?.len(), 1);
            Ok(())
        })
        .unwrap();
        assert_eq!(requests.get(), 2);

        crate::download::cache_only(true, || {
            crate::network::with_settings(first.path(), || {
                let row: Value = api(
                    &|_| panic!("offline cache hit requested network"),
                    "project/P1",
                    &[],
                )?;
                assert_eq!(row["body"], "cached public body");
                assert_eq!(modpack_details("P1")?.body, "cached public body");
                assert_eq!(releases("P1")?.len(), 1);
                assert!(
                    api::<Value>(
                        &|_| panic!("offline cache miss requested network"),
                        "project/P2",
                        &[]
                    )
                    .is_err()
                );
                Ok(())
            })
            .unwrap();
            crate::network::with_settings(second.path(), || {
                assert!(
                    api::<Value>(
                        &|_| panic!("other root requested network"),
                        "project/P1",
                        &[]
                    )
                    .is_err()
                );
                Ok(())
            })
            .unwrap();
        });
        assert_eq!(requests.get(), 2);
    }

    #[test]
    fn truncated_cache_refreshes_but_malformed_http_is_never_cached() {
        let root = tempfile::tempdir().unwrap();
        let url = "https://api.modrinth.com/v2/project/P1";
        crate::network::with_settings(root.path(), || {
            let row: Value = api(
                &|_| Ok(body(&json!({"id":"P1","body":"first"}))),
                "project/P1",
                &[],
            )?;
            assert_eq!(row["body"], "first");
            fs::write(cache_path(url).unwrap(), b"{").unwrap();
            let row: Value = api(
                &|_| Ok(body(&json!({"id":"P1","body":"refreshed"}))),
                "project/P1",
                &[],
            )?;
            assert_eq!(row["body"], "refreshed");
            assert!(api::<Value>(&|_| Ok(Body::builder().data(b"{")), "project/P2", &[],).is_err());
            assert!(
                !cache_path("https://api.modrinth.com/v2/project/P2")
                    .unwrap()
                    .exists()
            );
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn cache_write_failure_does_not_hide_online_response() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("runtime")).unwrap();
        fs::write(root.path().join("runtime/catalog"), b"not a directory").unwrap();
        crate::network::with_settings(root.path(), || {
            let row: Value = api(
                &|_| Ok(body(&json!({"id":"P1","body":"online"}))),
                "project/P1",
                &[],
            )?;
            assert_eq!(row["body"], "online");
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn cancellation_during_archive_stream_never_publishes() {
        use std::io::Cursor;

        struct CancelReader {
            root: PathBuf,
            id: String,
            bytes: Cursor<&'static [u8]>,
        }
        impl Read for CancelReader {
            fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
                let count = self.bytes.read(output)?;
                if count != 0 {
                    crate::operation::cancel(&self.root, &self.id);
                }
                Ok(count)
            }
        }

        let root = tempfile::tempdir().unwrap();
        let cache = root.path().join("cache");
        let operation = crate::operation::Operation::begin(root.path(), "archive");
        let id = operation.id().to_owned();
        let downloads = Cell::new(0);
        let result = operation.run(|| {
            fetch_with(
                &|url| match url {
                    API => Ok(body(&record())),
                    CDN => {
                        downloads.set(downloads.get() + 1);
                        Ok(Body::builder().reader(CancelReader {
                            root: root.path().to_owned(),
                            id: id.clone(),
                            bytes: Cursor::new(b"abc"),
                        }))
                    }
                    _ => panic!("unexpected URL: {url}"),
                },
                None,
                &cache,
                "P1",
                "V1",
            )
        });
        assert!(result.unwrap_err().contains(crate::operation::CANCELLED));
        assert_eq!(downloads.get(), 1);
        assert!(fs::read_dir(cache.join("packs")).unwrap().next().is_none());
    }

    #[test]
    fn published_archive_rejects_late_cancellation() {
        let root = tempfile::tempdir().unwrap();
        let cache = root.path().join("cache");
        let operation = crate::operation::Operation::begin(root.path(), "archive");
        let id = operation.id().to_owned();
        let path = operation
            .run(|| {
                fetch_with(
                    &|url| match url {
                        API => Ok(body(&record())),
                        CDN => Ok(Body::builder().data(b"abc")),
                        _ => panic!("unexpected URL: {url}"),
                    },
                    None,
                    &cache,
                    "P1",
                    "V1",
                )
            })
            .unwrap();
        assert_eq!(fs::read(path).unwrap(), b"abc");
        assert!(!crate::operation::cancel(root.path(), &id));
    }

    #[test]
    fn modpack_tags_intersect_and_organization_links_use_ids() {
        let rows=filtered(&|url|{
            let url=Url::parse(url).unwrap();
            let args:std::collections::HashMap<_,_>=url.query_pairs().collect();
            assert_eq!(args["index"],"updated");
            assert_eq!(args["facets"],r#"[["project_type:modpack"],["categories:quests"],["categories:magic"],["categories:fabric","categories:forge"],["versions:1.21.1","versions:1.21.2"],["open_source:true"]]"#);
            Ok(body(&json!({"hits":[{"project_type":"modpack","project_id":"P1","slug":"real-pack","organization":"Team","organization_id":"o1","title":"Pack","author":"A","description":"","downloads":1}]})))
        },None,"",30,"updated",Filters{tags:&["quests".into(),"magic".into()],loaders:&["fabric".into(),"forge".into()],versions:&["1.21.1".into(),"1.21.2".into()],open_source:true}).unwrap();
        assert_eq!(
            rows[0].project_url.as_deref(),
            Some("https://modrinth.com/modpack/real-pack")
        );
        assert_eq!(
            rows[0].author_url.as_deref(),
            Some("https://modrinth.com/organization/o1")
        );
        assert_eq!(rows[0].author, "Team");
    }

    #[test]
    fn untrusted_icons_do_not_hide_modpacks() {
        for icon in [
            None,
            Some("https://cdn.modrinth.com.evil.test/x"),
            Some("http://cdn.modrinth.com/x"),
        ] {
            let rows = search_with(&|_| Ok(body(&json!({"hits":[{"project_type":"modpack","project_id":"P1","title":"Winter","author":"A","description":"","downloads":1,"icon_url":icon}]}))),None,"",0).unwrap();
            assert_eq!(rows[0].icon_url, None);
        }
    }

    #[test]
    fn releases_keep_version_metadata_and_exclude_wrong_or_ambiguous_archives() {
        let mut other = record();
        other["project_id"] = json!("Other");
        let mut ambiguous = record();
        let duplicate = ambiguous["files"][0].clone();
        ambiguous["files"].as_array_mut().unwrap().push(duplicate);
        let mut jar = record();
        jar["files"][0]["filename"] = json!("item.jar");
        let request = |url: &str| {
            assert_eq!(
                url,
                "https://api.modrinth.com/v2/project/P1/version?include_changelog=false"
            );
            Ok(body(&json!([other, ambiguous, jar, record()])))
        };
        assert_eq!(
            releases_with(&request, None, "P1").unwrap(),
            [PackRelease {
                release_type: "beta".into(),
                id: "V1".into(),
                name: "Winter".into(),
                number: "1.2.3".into(),
                games: vec!["1.21.1".into(), "1.21.2".into()],
                loaders: vec!["fabric".into(), "quilt".into()],
            }]
        );
    }

    #[test]
    fn rejects_untrusted_ids_before_any_request() {
        let request = |_: &str| panic!("unexpected request");
        let cache = Path::new("unused");
        for id in ["", "../version", "V1?x", "https://example.org/pack.mrpack"] {
            assert!(releases_with(&request, None, id).is_err());
            assert!(fetch_with(&request, None, cache, id, "V1").is_err());
            assert!(fetch_with(&request, None, cache, "P1", id).is_err());
        }
    }

    #[test]
    fn rejects_mismatched_version_and_unsafe_metadata_before_download() {
        let dir = tempfile::tempdir().unwrap();
        for (pointer, value) in [
            ("/project_id", json!("Other")),
            ("/id", json!("Other")),
            ("/status", json!("draft")),
            ("/files/0/size", json!(0)),
            ("/files/0/size", json!(MAX_ARCHIVE + 1)),
            ("/files/0/hashes/sha512", json!("z".repeat(128))),
            ("/files/0/filename", json!("other.mrpack")),
            ("/files/0/url", json!("https://example.org/x.mrpack")),
            ("/files/0/url", json!(CDN.replace("/P1/", "/P2/"))),
            ("/files/0/url", json!(CDN.replace("/V1/", "/V2/"))),
            ("/files/0/url", json!(CDN.replace("Snow", "%2e%2e/Snow"))),
            ("/files/0/url", json!(format!("{CDN}?download=1"))),
        ] {
            let mut version = record();
            *version.pointer_mut(pointer).unwrap() = value;
            let request = |url: &str| {
                assert_eq!(url, API);
                Ok(body(&version))
            };
            assert!(
                fetch_with(&request, None, dir.path(), "P1", "V1").is_err(),
                "{version}"
            );
        }
    }

    #[test]
    fn verifies_before_publication_and_rechecks_the_cache() {
        let dir = tempfile::tempdir().unwrap();
        let downloads = Cell::new(0);
        let fetch = |data: &[u8]| {
            let request = |url: &str| match url {
                API => Ok(body(&record())),
                CDN => {
                    downloads.set(downloads.get() + 1);
                    Ok(Body::builder().data(data))
                }
                _ => panic!("unexpected URL: {url}"),
            };
            fetch_with(&request, None, dir.path(), "P1", "V1")
        };
        for bad in ["ab", "abcd", "abd"] {
            assert!(fetch(bad.as_bytes()).is_err());
            assert!(
                fs::read_dir(dir.path().join("packs"))
                    .unwrap()
                    .next()
                    .is_none()
            );
        }
        let path = fetch(b"abc").unwrap();
        assert_eq!(path.extension().unwrap(), "mrpack");
        assert_eq!(fetch(b"bad").unwrap(), path);
        assert_eq!(downloads.get(), 4);
        fs::write(&path, b"bad").unwrap();
        assert_eq!(fetch(b"abc").unwrap(), path);
        assert_eq!(downloads.get(), 5);
        assert_eq!(fs::read(path).unwrap(), b"abc");
    }
}
