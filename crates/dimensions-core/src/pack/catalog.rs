use std::{
    fs::File,
    io::{self, Read, Write},
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};

use serde::{Deserialize, de::DeserializeOwned};
use sha2::{Digest, Sha512};
use tempfile::NamedTempFile;
use url::Url;

use super::{MAX_ARCHIVE, MIB, Request, allowed, client, directory, hex, transfer, validate_path};

mod content;
use content::Content;
pub use content::{content_releases, fetch_content, search_content};

const INVALID: &str = "Modrinth returned invalid pack information";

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
    let p: serde_json::Value = api(&client("Modrinth"), &format!("project/{project}"), &[])?;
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
    let request = client("Modrinth");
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
    let (all, games, tags) = std::thread::scope(|scope| {
        let games = scope.spawn(|| api::<Vec<Game>>(&request, "tag/game_version", &[]));
        let tags = scope.spawn(|| api::<Vec<Tag>>(&request, "tag/category", &[]));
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

pub fn search_modpacks(
    query: &str,
    offset: u32,
    sort: &str,
    filters: Filters<'_>,
) -> Result<Vec<PackProject>, String> {
    filtered(&client("Modrinth"), None, query, offset, sort, filters)
}

pub fn releases(project: &str) -> Result<Vec<PackRelease>, String> {
    releases_with(&client("Modrinth"), None, project)
}

pub fn fetch(cache: &Path, project: &str, version: &str) -> Result<PathBuf, String> {
    fetch_with(&client("Modrinth"), None, cache, project, version)
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn api<T: DeserializeOwned>(
    request: &Request<'_>,
    path: &str,
    params: &[(&str, &str)],
) -> Result<T, String> {
    let mut url = Url::parse("https://api.modrinth.com/v2/").unwrap();
    url.path_segments_mut()
        .unwrap()
        .pop_if_empty()
        .extend(path.split('/'));
    if !params.is_empty() {
        url.query_pairs_mut().extend_pairs(params);
    }
    crate::network::catalog_response("Modrinth", INVALID, 8 * MIB, || request(url.as_str()))
}

fn search_with(
    request: &Request<'_>,
    content: Option<Content<'_>>,
    query: &str,
    offset: u32,
) -> Result<Vec<PackProject>, String> {
    filtered(
        request,
        content,
        query,
        offset,
        "relevance",
        Filters::default(),
    )
}

fn filtered(
    request: &Request<'_>,
    content: Option<Content<'_>>,
    query: &str,
    offset: u32,
    sort: &str,
    filters: Filters<'_>,
) -> Result<Vec<PackProject>, String> {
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
    Ok(projects)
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
    let record: Version = api(request, &format!("version/{version}"), &[])?;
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
                    return Ok(path);
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => (),
            Err(e) => return Err(e),
        }
        let body = request(&self.url).map_err(io::Error::other)?;
        let mut staged = NamedTempFile::new_in(packs)?;
        self.verify(body.into_reader(), &mut staged)?;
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
