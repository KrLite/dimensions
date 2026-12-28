use std::{
    collections::{HashMap, HashSet, VecDeque},
    fs::{self, File},
    io::{self, BufReader, ErrorKind, Read, Write},
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};

use crate::requirements::{self, Requirement};
use crate::{mods::Target, neo_mod};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::json;
use sha2::{Digest, Sha256, Sha512};
use tempfile::NamedTempFile;
use ureq::{Agent, Body, http::Response};
use url::Url;
use zip::ZipArchive;

const MAX_FILES: usize = 64;
const MAX_JAR: u64 = 256 * 1024 * 1024;
const INVALID: &str = "Modrinth returned invalid mod information";
const CONFLICT: &str = "The required mods conflict with each other";
const LIMIT: &str = "This mod and its dependencies exceed the download limit";
const CHANGED: &str = "The mod selection changed. Review the installation again.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    pub id: String,
    pub title: String,
    pub description: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    pub replacing: Option<String>,
    pub releases: Vec<(String, String)>,
    pub files: Vec<String>,
    pub edges: Vec<(String, String)>,
    pub digest: String,
}

fn loader(target: &Target) -> &'static str {
    match target {
        Target::Fabric => "fabric",
        Target::NeoForge(_) => "neoforge",
    }
}

fn minecraft<'a>(target: &'a Target, mc: &'a str) -> &'a str {
    match target {
        Target::Fabric => mc,
        Target::NeoForge(neo) => &neo.minecraft,
    }
}

pub fn search(query: &str, mc: &str, target: Target) -> Result<Vec<Project>, String> {
    search_with(&client(), query, mc, target)
}

pub fn plan(
    game: &Path,
    project: &str,
    mc: &str,
    repair: Option<&str>,
    target: Target,
) -> Result<Plan, String> {
    plan_with(&client(), game, &[project], mc, repair, target)
}

pub fn plan_batch(
    game: &Path,
    projects: &[String],
    mc: &str,
    target: Target,
) -> Result<Plan, String> {
    plan_with(&client(), game, projects, mc, None, target)
}

pub fn install(
    game: &Path,
    project: &str,
    mc: &str,
    digest: &str,
    repair: Option<&str>,
    target: Target,
) -> Result<(), String> {
    install_with(&client(), game, &[project], mc, digest, repair, target)
}

pub fn install_batch(
    game: &Path,
    projects: &[String],
    mc: &str,
    digest: &str,
    target: Target,
) -> Result<(), String> {
    install_with(&client(), game, projects, mc, digest, None, target)
}

// A Fabric ID is not a Modrinth project ID. The selected project is only a
// candidate until the root JAR itself passes the loader's requirements.
pub struct RepairKeys<'a> {
    log: &'a str,
    digest: Option<String>,
}

impl<'a> RepairKeys<'a> {
    pub fn new(log: &'a str) -> Self {
        Self { log, digest: None }
    }

    pub fn key(&mut self, id: &str) -> String {
        let digest = self.digest.get_or_insert_with(|| repair_digest(self.log));
        format!("{id}:{digest}")
    }
}

fn repair_digest(log: &str) -> String {
    format!("{:x}", Sha256::digest(log.as_bytes()))
}

fn constraints(
    game: &Path,
    repair: Option<&str>,
    target: &Target,
) -> Result<Vec<Requirement>, String> {
    let Some(key) = repair else {
        return Ok(Vec::new());
    };
    if target != &Target::Fabric {
        return Err(CHANGED.into());
    }
    let (id, digest) = key.split_once(':').ok_or(CHANGED)?;
    let log = crate::runtime::log_report(game)?.text;
    if repair_digest(&log) != digest {
        return Err(CHANGED.into());
    }
    let mut issues = requirements::parse(&log);
    issues.retain(|issue| issue.id == id);
    if issues.is_empty()
        || !issues
            .iter()
            .all(|r| requirements::can_install(r) && r.installed == issues[0].installed)
    {
        return Err("No unambiguous repair in the current log".into());
    }
    Ok(issues)
}

type Request<'a> = dyn Fn(&str) -> Result<Response<Body>, ureq::Error> + 'a;

fn client() -> impl Fn(&str) -> Result<Response<Body>, ureq::Error> {
    let timeout = Some(Duration::from_secs(15));
    let agent = Agent::new_with_config(
        crate::network::builder()
            .timeout_resolve(timeout)
            .timeout_connect(timeout)
            .timeout_per_read(Some(Duration::from_secs(60)))
            .timeout_per_write(timeout)
            .timeout_global(Some(Duration::from_secs(300)))
            .build(),
    );
    move |url| {
        agent
            .get(url)
            .header("Accept-Encoding", "identity")
            .header(
                "User-Agent",
                concat!(
                    "deltaiota/Dimensions/",
                    env!("CARGO_PKG_VERSION"),
                    " (https://github.com/deltaiota/Dimensions)"
                ),
            )
            .call()
    }
}

fn get(request: &Request<'_>, url: &str) -> Result<Body, String> {
    let response = request(url).map_err(|e| match e {
        ureq::Error::StatusCode(code) => format!("Modrinth request failed (HTTP {code})"),
        _ => "Could not reach Modrinth".into(),
    })?;
    if response.status() != 200 {
        return Err(format!(
            "Modrinth request failed (HTTP {})",
            response.status()
        ));
    }
    Ok(response.into_body())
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
    get(request, url.as_str())?
        .with_config()
        .limit(8 * 1024 * 1024)
        .read_json()
        .map_err(|_| INVALID.into())
}

fn valid_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

fn client_side(side: Option<&str>) -> bool {
    matches!(side, Some("required" | "optional"))
}

fn supports_client(environment: &str) -> bool {
    matches!(
        environment,
        "client_only"
            | "client_and_server"
            | "client_only_server_optional"
            | "singleplayer_only"
            | "server_only_client_optional"
            | "client_or_server"
            | "client_or_server_prefers_both"
    )
}

fn search_with(
    request: &Request<'_>,
    query: &str,
    mc: &str,
    target: Target,
) -> Result<Vec<Project>, String> {
    #[derive(Deserialize)]
    struct Results {
        hits: Vec<Hit>,
    }
    #[derive(Deserialize)]
    struct Hit {
        project_id: String,
        project_type: String,
        title: String,
        description: String,
        categories: Vec<String>,
        versions: Vec<String>,
        environment: Option<Vec<String>>,
        client_side: Option<String>,
    }

    let mc = minecraft(&target, mc);
    let loader = loader(&target);
    let facets = json!([
        ["project_type:mod"],
        [format!("categories:{loader}")],
        [format!("versions:{mc}")],
        ["client_side:required", "client_side:optional"]
    ]);
    let results: Results = api(
        request,
        "search",
        &[
            ("query", query),
            ("facets", &facets.to_string()),
            ("limit", "30"),
        ],
    )?;
    let mut projects = Vec::new();
    for hit in results.hits {
        if hit.project_type == "mod"
            && valid_id(&hit.project_id)
            && hit.categories.iter().any(|c| c == loader)
            && hit.versions.iter().any(|v| v == mc)
            && hit.environment.as_ref().map_or_else(
                || client_side(hit.client_side.as_deref()),
                |env| env.iter().any(|e| supports_client(e)),
            )
            && !projects.iter().any(|p: &Project| p.id == hit.project_id)
        {
            projects.push(Project {
                id: hit.project_id,
                title: hit.title,
                description: hit.description,
            });
            if projects.len() == 30 {
                break;
            }
        }
    }
    Ok(projects)
}

#[derive(Deserialize)]
struct Record {
    id: String,
    project_id: String,
    project_type: Option<String>,
    version_type: String,
    version_number: String,
    status: String,
    date_published: String,
    loaders: Vec<String>,
    game_versions: Vec<String>,
    environment: Option<String>,
    dependencies: Vec<Dependency>,
    files: Vec<Artifact>,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum Kind {
    Required,
    Incompatible,
    Optional,
    Embedded,
}

#[derive(Deserialize)]
struct Dependency {
    dependency_type: Kind,
    project_id: Option<String>,
    version_id: Option<String>,
}

impl Dependency {
    fn matches(&self, release: &Release) -> bool {
        match self.version_id.as_deref() {
            Some(id) => release.id == id,
            None => self.project_id.as_ref() == Some(&release.project),
        }
    }
}

#[derive(Deserialize)]
struct Artifact {
    filename: String,
    url: String,
    size: u64,
    primary: bool,
    hashes: Hashes,
}

#[derive(Deserialize)]
struct Hashes {
    sha512: String,
}

struct Release {
    project: String,
    version: String,
    id: String,
    dependencies: Vec<Dependency>,
    file: Artifact,
}

// Compare the original path, before URL parsing can normalize dot segments. A literal
// '+' in a CDN path is not a space as it would be in form data.
fn matches_filename(mut encoded: &str, name: &str) -> bool {
    if !encoded.is_ascii() || encoded.contains(['?', '#', ' ']) {
        return false;
    }
    for byte in name.bytes() {
        if let Some(hex) = encoded.strip_prefix('%') {
            if hex.len() < 2 || u8::from_str_radix(&hex[..2], 16) != Ok(byte) {
                return false;
            }
            encoded = &hex[2..];
        } else if encoded.as_bytes().first() == Some(&byte) {
            encoded = &encoded[1..];
        } else {
            return false;
        }
    }
    encoded.is_empty()
}

fn reserved_name(name: &str) -> bool {
    let stem = name.split('.').next().unwrap().trim_end();
    if ["con", "prn", "aux", "nul"]
        .iter()
        .any(|s| stem.eq_ignore_ascii_case(s))
    {
        return true;
    }
    let Some((prefix, suffix)) = stem.split_at_checked(3) else {
        return false;
    };
    (prefix.eq_ignore_ascii_case("com") || prefix.eq_ignore_ascii_case("lpt"))
        && matches!(suffix.as_bytes(), [b'1'..=b'9'])
}

impl Artifact {
    fn valid(&self, project: &str, id: &str) -> bool {
        let name = &self.filename;
        let hash = &self.hashes.sha512;
        (1..=MAX_JAR).contains(&self.size)
            && hash.len() == 128
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && name.len() + ".disabled".len() <= 255
            && name.ends_with(".jar")
            && !name.starts_with('.')
            && !name.contains(['/', '\\', ':', '%', '<', '>', '"', '|', '?', '*'])
            && !name.chars().any(char::is_control)
            && !reserved_name(name)
            && self
                .url
                .strip_prefix(&format!(
                    "https://cdn.modrinth.com/data/{project}/versions/{id}/"
                ))
                .is_some_and(|leaf| matches_filename(leaf, name))
    }
}

fn load(
    request: &Request<'_>,
    mc: &str,
    project: Option<&str>,
    pin: Option<&str>,
    required: &[Requirement],
    target: &Target,
) -> Result<Release, String> {
    #[derive(Deserialize)]
    struct Side {
        id: String,
        project_type: String,
        client_side: Option<String>,
    }

    let mut records: Vec<Record> = if let Some(id) = pin {
        vec![api(request, &format!("version/{id}"), &[])?]
    } else {
        let project = project.ok_or(INVALID)?;
        api(
            request,
            &format!("project/{project}/version"),
            &[
                ("loaders", &format!(r#"["{}"]"#, loader(target))),
                ("game_versions", &json!([mc]).to_string()),
                ("include_changelog", "false"),
            ],
        )?
    };
    records.sort_unstable_by(|a, b| {
        b.date_published
            .cmp(&a.date_published)
            .then(a.id.cmp(&b.id))
    });
    let mut info: Option<Side> = None;
    for mut record in records {
        if !valid_id(&record.id)
            || !valid_id(&record.project_id)
            || record.project_type.as_deref().is_some_and(|t| t != "mod")
            || record
                .environment
                .as_deref()
                .is_some_and(|e| !supports_client(e))
            || project.is_some_and(|p| p != record.project_id)
            || pin.is_some_and(|id| id != record.id)
            || record.version_type != "release"
            || record.version_number.trim().is_empty()
            || record.version_number.len() > 256
            || record.version_number.chars().any(char::is_control)
            || !required
                .iter()
                .all(|r| requirements::accepts(r, &record.version_number))
            || !matches!(record.status.as_str(), "listed" | "unlisted")
            || !record.loaders.iter().any(|l| l == loader(target))
            || !record.game_versions.iter().any(|v| v == mc)
        {
            continue;
        }
        if record.files.is_empty() {
            continue;
        }
        let primary = record.files.iter().position(|f| f.primary).unwrap_or(0);
        let mut file = record.files.swap_remove(primary);
        if !file.valid(&record.project_id, &record.id) {
            continue;
        }
        // A client-compatible version can also belong to a modpack or a plugin.
        if record.project_type.is_none() || record.environment.is_none() {
            let side = match &info {
                Some(side) => side,
                None => info.insert(api(
                    request,
                    &format!("project/{}", record.project_id),
                    &[],
                )?),
            };
            if side.id != record.project_id
                || side.project_type != "mod"
                || (record.environment.is_none() && !client_side(side.client_side.as_deref()))
            {
                continue;
            }
        }
        if record.dependencies.len() > 1024 {
            return Err(LIMIT.into());
        }
        for dep in &record.dependencies {
            if matches!(dep.dependency_type, Kind::Required | Kind::Incompatible)
                && ((dep.project_id.is_none() && dep.version_id.is_none())
                    || dep.project_id.as_deref().is_some_and(|p| !valid_id(p))
                    || dep.version_id.as_deref().is_some_and(|id| !valid_id(id)))
            {
                return Err(INVALID.into());
            }
        }
        file.hashes.sha512.make_ascii_lowercase();
        return Ok(Release {
            version: record.version_number,
            project: record.project_id,
            id: record.id,
            dependencies: record.dependencies,
            file,
        });
    }
    Err(format!(
        "No compatible {} release for {} on Minecraft {mc}",
        match target {
            Target::Fabric => "Fabric",
            Target::NeoForge(_) => "NeoForge",
        },
        pin.or(project).unwrap()
    ))
}

struct Resolution {
    root_count: usize,
    versions: Vec<Rc<Release>>,
}

fn resolve(
    request: &Request<'_>,
    projects: &[impl AsRef<str>],
    mc: &str,
    required: &[Requirement],
    target: &Target,
) -> Result<Resolution, String> {
    if projects.len() > MAX_FILES {
        return Err(LIMIT.into());
    }
    if projects.is_empty() || projects.iter().any(|p| !valid_id(p.as_ref())) {
        return Err(INVALID.into());
    }
    let root_project = projects[0].as_ref();
    let mut latest = HashMap::<String, Rc<Release>>::new();
    let mut fetched = HashMap::<String, Rc<Release>>::new();
    let mut lookup = |project: Option<&str>, pin: Option<&str>| -> Result<Rc<Release>, String> {
        let cached = match pin {
            Some(id) => fetched.get(id),
            None => latest.get(project.ok_or(INVALID)?),
        };
        if let Some(release) = cached {
            if project.is_some_and(|p| p != release.project) {
                return Err(INVALID.into());
            }
            return Ok(Rc::clone(release));
        }
        if fetched.len() >= 2 * MAX_FILES || (pin.is_none() && latest.len() >= MAX_FILES) {
            return Err(LIMIT.into());
        }
        let filters = if project == Some(root_project) {
            required
        } else {
            &[]
        };
        let release = Rc::new(load(request, mc, project, pin, filters, target)?);
        if pin.is_none() {
            latest.insert(release.project.clone(), Rc::clone(&release));
        }
        if let Some(other) = fetched.insert(release.id.clone(), Rc::clone(&release))
            && other.project != release.project
        {
            return Err(INVALID.into());
        }
        Ok(release)
    };

    let mut roots = Vec::with_capacity(projects.len());
    for project in projects {
        let project = project.as_ref();
        if !roots.iter().any(|v: &Rc<Release>| v.project == project) {
            roots.push(lookup(Some(project), None)?);
        }
    }
    let mut preferred = HashMap::<String, Rc<Release>>::new();
    // Explicit roots stay fixed. A late pin can displace a floating dependency;
    // walk again from all roots so its private requirements don't leak into the plan.
    'walk: for _ in 0..MAX_FILES {
        let mut selected = roots.clone();
        let mut pinned: HashSet<_> = roots.iter().map(|v| v.id.clone()).collect();
        let mut pending = VecDeque::<String>::new();
        let mut conflict = false;
        let mut index = 0;
        while index < selected.len() || !pending.is_empty() {
            if index == selected.len() {
                let project = pending.pop_front().unwrap();
                if selected.iter().any(|v| v.project == project) {
                    continue;
                }
                selected.push(match preferred.get(&project) {
                    Some(release) => Rc::clone(release),
                    None => lookup(Some(&project), None)?,
                });
            }
            if selected.len() > MAX_FILES {
                return Err(LIMIT.into());
            }
            let parent = Rc::clone(&selected[index]);
            index += 1;
            for dep in &parent.dependencies {
                if !matches!(dep.dependency_type, Kind::Required) {
                    continue;
                }
                let Some(id) = dep.version_id.as_deref() else {
                    let project = dep.project_id.as_ref().ok_or(INVALID)?;
                    if !pending.contains(project) {
                        pending.push_back(project.clone());
                        if pending.len() > MAX_FILES {
                            return Err(LIMIT.into());
                        }
                    }
                    continue;
                };
                let child = lookup(dep.project_id.as_deref(), Some(id))?;
                if let Some(current) = selected.iter().find(|v| v.project == child.project) {
                    if current.id != id {
                        if pinned.contains(&current.id) {
                            conflict = true;
                            continue;
                        }
                        preferred.insert(child.project.clone(), child);
                        continue 'walk;
                    }
                } else {
                    selected.push(child);
                }
                pinned.insert(id.to_owned());
            }
        }
        let count = preferred.len();
        preferred.retain(|_, v| pinned.contains(&v.id));
        if preferred.len() != count {
            continue;
        }
        if conflict {
            return Err(CONFLICT.into());
        }
        validate_batch(&selected)?;
        selected[roots.len()..].sort_unstable_by(|a, b| a.project.cmp(&b.project));
        return Ok(Resolution {
            root_count: roots.len(),
            versions: selected,
        });
    }
    Err(CONFLICT.into())
}

fn validate_batch(selected: &[Rc<Release>]) -> Result<(), String> {
    let mut names = HashSet::new();
    let mut total = 0;
    for version in selected {
        if !names.insert(version.file.filename.to_lowercase()) {
            return Err(CONFLICT.into());
        }
        total += version.file.size;
        if total > 1024 * 1024 * 1024 {
            return Err(LIMIT.into());
        }
        for dep in &version.dependencies {
            if matches!(dep.dependency_type, Kind::Incompatible)
                && selected.iter().any(|v| dep.matches(v))
            {
                return Err(CONFLICT.into());
            }
        }
    }
    Ok(())
}

fn metadata(path: &Path) -> io::Result<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    let linked = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    if linked {
        return Err(io::Error::other("Unexpected link in mod installation"));
    }
    Ok(meta)
}

fn directory(game: &Path, create: bool) -> io::Result<PathBuf> {
    let dir = game.join("mods");
    for path in [game, dir.as_path()] {
        if create {
            fs::create_dir_all(path)?;
        }
        if !metadata(path)?.is_dir() {
            return Err(io::Error::other("Not a mod directory"));
        }
    }
    Ok(dir)
}

// Share the local import/toggle lock, but never hold it across a network request.
fn lock(game: &Path) -> io::Result<File> {
    let path = game.join(".mods.lock");
    let file = match File::create_new(&path) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists && metadata(&path)?.is_file() => {
            File::options().read(true).write(true).open(path)?
        }
        result => result?,
    };
    file.lock()?;
    Ok(file)
}

#[derive(Deserialize)]
struct Fabric {
    #[serde(default, rename = "schemaVersion")]
    schema_version: u32,
    id: String,
    version: String,
    environment: Option<String>,
    #[serde(default)]
    provides: Vec<String>,
}

fn inspect(file: &File) -> io::Result<Fabric> {
    const LIMIT: u64 = 1024 * 1024;
    let mut archive = ZipArchive::new(BufReader::new(file))?;
    if archive.file_names().any(|name| {
        name.contains(['\\', ':'])
            || name.chars().any(char::is_control)
            || name
                .strip_suffix('/')
                .unwrap_or(name)
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
    }) {
        return Err(io::Error::other("Unsafe JAR entry"));
    }
    let entry = archive
        .by_name("fabric.mod.json")
        .map_err(|_| io::Error::other("Missing fabric.mod.json"))?;
    let size = entry.size();
    if !entry.is_file() || size > LIMIT {
        return Err(io::Error::other("Invalid fabric.mod.json entry"));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    entry.take(size + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size {
        return Err(io::Error::other("Incorrect fabric.mod.json size"));
    }
    let fabric: Fabric = serde_json::from_slice(&bytes)?;
    if fabric.schema_version > 1
        || fabric.version.is_empty()
        || fabric.version.len() > 256
        || fabric
            .version
            .contains(|c: char| c.is_whitespace() || c.is_control())
        || fabric.ids().any(|id| !requirements::valid_id(id))
    {
        return Err(io::Error::other("Invalid Fabric mod metadata"));
    }
    Ok(fabric)
}

impl Fabric {
    fn ids(&self) -> impl Iterator<Item = &String> {
        std::iter::once(&self.id).chain(&self.provides)
    }
}

struct Outgoing {
    path: PathBuf,
    sha512: String,
}

#[derive(Default)]
struct Installed {
    outgoing: Option<Outgoing>,
    names: HashSet<String>,
    hashes: HashSet<String>,
}

fn installed(
    game: &Path,
    versions: &[Rc<Release>],
    incoming: Option<&HashSet<&str>>,
    required: Option<&Requirement>,
    target: &Target,
) -> io::Result<Installed> {
    let mut installed = Installed::default();
    let dir = match directory(game, false) {
        Ok(dir) => dir,
        Err(e)
            if e.kind() == ErrorKind::NotFound
                && incoming.is_none()
                && required.is_none_or(|r| r.installed.is_none()) =>
        {
            return Ok(installed);
        }
        Err(e) => return Err(e),
    };
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry
            .file_name()
            .into_string()
            .map_err(|_| io::Error::other("Invalid mod filename"))?;
        let mut base = name.to_lowercase();
        let disabled = base.ends_with(".disabled");
        if disabled {
            base.truncate(base.len() - ".disabled".len());
        }
        if base.starts_with('.') || !base.ends_with(".jar") {
            continue;
        }
        let path = entry.path();
        let meta = metadata(&path)?;
        if !meta.is_file() || meta.len() > MAX_JAR {
            return Err(io::Error::other(format!("Invalid installed mod: {name}")));
        }
        let candidate = !disabled && versions.iter().any(|v| v.file.size == meta.len());
        if candidate || incoming.is_some() || required.is_some() {
            let file = File::open(&path)?;
            let mut replace = false;
            if let Target::NeoForge(neo) = target
                && let Some(ids) = incoming
            {
                match neo_mod::inspect(&file, neo) {
                    Ok(entries) => {
                        if entries.iter().any(|entry| ids.contains(entry.id.as_str())) {
                            return Err(io::Error::other(format!("Mod already installed: {name}")));
                        }
                    }
                    Err(_) if disabled => (),
                    Err(e) => return Err(io::Error::other(format!("{name}: {e}"))),
                }
            } else if incoming.is_some() || required.is_some() {
                let fabric = match inspect(&file) {
                    Ok(value) => Some(value),
                    Err(_) if disabled => None,
                    Err(e) => return Err(io::Error::other(format!("{name}: {e}"))),
                };
                if let Some(fabric) = fabric {
                    if let Some(r) = required
                        && fabric.ids().any(|id| id == &r.id)
                    {
                        if disabled
                            || fabric.id != r.id
                            || installed.outgoing.is_some()
                            || r.installed.as_ref() != Some(&fabric.version)
                        {
                            return Err(io::Error::other(format!(
                                "Conflicting or changed mod: {name}"
                            )));
                        }
                        replace = true;
                    }
                    if !replace
                        && incoming
                            .is_some_and(|ids| fabric.ids().any(|id| ids.contains(id.as_str())))
                    {
                        return Err(io::Error::other(format!("Mod already installed: {name}")));
                    }
                }
            }
            if candidate || replace {
                use std::io::{Seek, SeekFrom};
                (&file).seek(SeekFrom::Start(0))?;
                let mut hash = Sha512::new();
                if io::copy(&mut (&file).take(meta.len() + 1), &mut hash)? != meta.len() {
                    return Err(io::Error::other(CHANGED));
                }
                let sha512 = format!("{:x}", hash.finalize());
                if replace {
                    installed.outgoing = Some(Outgoing { path, sha512 });
                    continue;
                }
                installed.hashes.insert(sha512);
            }
        }
        installed.names.insert(base);
    }
    if required.is_some_and(|r| r.installed.is_some()) && installed.outgoing.is_none() {
        return Err(io::Error::other(CHANGED));
    }
    Ok(installed)
}

struct Review<'a> {
    pending: Vec<&'a Artifact>,
    digest: String,
    outgoing: Option<Outgoing>,
}

fn review<'a>(
    game: &Path,
    mc: &str,
    resolution: &'a Resolution,
    incoming: Option<&HashSet<&str>>,
    repair: Option<&str>,
    required: Option<&Requirement>,
    target: &Target,
) -> Result<Review<'a>, String> {
    let versions = &resolution.versions;
    let installed =
        installed(game, versions, incoming, required, target).map_err(|e| e.to_string())?;
    let mut pending = Vec::new();
    let mut digest = Sha256::new();
    let mut field = |bytes: &[u8]| {
        digest.update((bytes.len() as u64).to_be_bytes());
        digest.update(bytes);
    };
    field(game.as_os_str().as_encoded_bytes());
    field(mc.as_bytes());
    field(loader(target).as_bytes());
    if let Target::NeoForge(neo) = target {
        field(neo.version.as_bytes());
    }
    field(repair.unwrap_or_default().as_bytes());
    // The first releases are explicit roots, even if one also requires another.
    if resolution.root_count > 1 {
        field(&(resolution.root_count as u64).to_be_bytes());
    }
    if let Some(old) = &installed.outgoing {
        field(old.path.as_os_str().as_encoded_bytes());
        field(old.sha512.as_bytes());
    }
    for (index, release) in versions.iter().enumerate() {
        let file = &release.file;
        let present = installed.hashes.contains(&file.hashes.sha512);
        if present && repair.is_some() && index == 0 {
            return Err(
                "This dependency is already installed. Retry Minecraft to refresh its log.".into(),
            );
        }
        if !present {
            if installed.names.contains(&file.filename.to_lowercase()) {
                return Err(format!("Mod already installed: {}", file.filename));
            }
            pending.push(file);
        }
        field(release.project.as_bytes());
        field(release.id.as_bytes());
        field(release.version.as_bytes());
        field(&(release.dependencies.len() as u64).to_be_bytes());
        for dep in &release.dependencies {
            if matches!(dep.dependency_type, Kind::Required) {
                field(dep.project_id.as_deref().unwrap_or_default().as_bytes());
                field(dep.version_id.as_deref().unwrap_or_default().as_bytes());
            }
        }
        field(file.filename.as_bytes());
        field(file.url.as_bytes());
        field(file.hashes.sha512.as_bytes());
        field(&file.size.to_be_bytes());
        field(&[u8::from(present)]);
    }
    if pending.is_empty() {
        return Err("This mod is already installed".into());
    }
    Ok(Review {
        pending,
        digest: format!("{:x}", digest.finalize()),
        outgoing: installed.outgoing,
    })
}

fn plan_with(
    request: &Request<'_>,
    game: &Path,
    projects: &[impl AsRef<str>],
    mc: &str,
    repair: Option<&str>,
    target: Target,
) -> Result<Plan, String> {
    let mc = minecraft(&target, mc);
    let required = constraints(game, repair, &target)?;
    let resolution = resolve(request, projects, mc, &required, &target)?;
    let Review {
        pending,
        digest,
        outgoing,
    } = review(
        game,
        mc,
        &resolution,
        None,
        repair,
        required.first(),
        &target,
    )?;
    let versions = &resolution.versions;
    let mut edges = Vec::new();
    for parent in versions {
        let mut seen = [false; MAX_FILES];
        for dep in &parent.dependencies {
            if !matches!(dep.dependency_type, Kind::Required) {
                continue;
            }
            let index = versions
                .iter()
                .position(|v| dep.matches(v))
                .ok_or(INVALID)?;
            if !seen[index] {
                seen[index] = true;
                edges.push((
                    parent.file.filename.clone(),
                    versions[index].file.filename.clone(),
                ));
            }
        }
    }
    Ok(Plan {
        replacing: outgoing.map(|old| old.path.file_name().unwrap().to_string_lossy().into_owned()),
        releases: versions
            .iter()
            .map(|v| (v.file.filename.clone(), v.version.clone()))
            .collect(),
        files: pending.iter().map(|file| file.filename.clone()).collect(),
        edges,
        digest,
    })
}

fn stage(request: &Request<'_>, dir: &Path, file: &Artifact) -> Result<NamedTempFile, String> {
    let mut temp = NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
    let mut body = get(request, &file.url)?.into_reader();
    let mut remaining = file.size;
    let mut hash = Sha512::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let n = body.read(&mut buffer).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if n as u64 > remaining {
            return Err("Mod download exceeds the expected size".into());
        }
        remaining -= n as u64;
        hash.update(&buffer[..n]);
        temp.write_all(&buffer[..n]).map_err(|e| e.to_string())?;
    }
    if remaining != 0 || format!("{:x}", hash.finalize()) != file.hashes.sha512 {
        return Err("Mod download failed verification".into());
    }
    Ok(temp)
}

fn publish(staged: Vec<(NamedTempFile, PathBuf)>) -> Result<(), String> {
    let mut published = Vec::with_capacity(staged.len());
    for (temp, path) in staged {
        match temp.persist_noclobber(&path) {
            Ok(file) => published.push((path, file)),
            Err(e) => {
                let mut failure = format!("Could not install {}: {}", path.display(), e.error);
                for (path, file) in published.into_iter().rev() {
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::MetadataExt;
                        let same = file.metadata().and_then(|old| {
                            metadata(&path)
                                .map(|now| old.dev() == now.dev() && old.ino() == now.ino())
                        });
                        if !matches!(same, Ok(true)) {
                            failure.push_str(&format!("; could not roll back {}", path.display()));
                            continue;
                        }
                    }
                    drop(file);
                    if let Err(e) = fs::remove_file(&path) {
                        failure.push_str(&format!("; could not roll back {}: {e}", path.display()));
                    }
                }
                return Err(failure);
            }
        }
    }
    Ok(())
}

fn install_with(
    request: &Request<'_>,
    game: &Path,
    projects: &[impl AsRef<str>],
    mc: &str,
    digest: &str,
    repair: Option<&str>,
    target: Target,
) -> Result<(), String> {
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(CHANGED.into());
    }
    let mc = minecraft(&target, mc);
    let required = constraints(game, repair, &target)?;
    let resolution = resolve(request, projects, mc, &required, &target)?;
    let Review {
        pending,
        digest: current,
        ..
    } = review(
        game,
        mc,
        &resolution,
        None,
        repair,
        required.first(),
        &target,
    )?;
    if current != digest {
        return Err(CHANGED.into());
    }
    let mut staged = Vec::with_capacity(pending.len());
    let mut fabric_ids = Vec::new();
    let mut neo = Vec::new();
    for file in pending {
        let dir = directory(game, staged.is_empty()).map_err(|e| e.to_string())?;
        let temp = stage(request, &dir, file).map_err(|e| format!("{}: {e}", file.filename))?;
        let error = |e: io::Error| format!("{}: {e}", file.filename);
        match &target {
            Target::NeoForge(platform) => {
                neo.extend(neo_mod::inspect(temp.as_file(), platform).map_err(error)?)
            }
            Target::Fabric => {
                let fabric = inspect(temp.as_file()).map_err(error)?;
                if !matches!(fabric.environment.as_deref(), None | Some("*" | "client")) {
                    return Err(format!("{}: Not a Fabric client mod", file.filename));
                }
                if staged.is_empty()
                    && !required
                        .iter()
                        .all(|r| r.id == fabric.id && requirements::accepts(r, &fabric.version))
                {
                    return Err(format!(
                        "{} {} does not satisfy the required Fabric ID and version",
                        fabric.id, fabric.version
                    ));
                }
                fabric_ids.push(fabric.id);
                fabric_ids.extend(fabric.provides);
            }
        }
        temp.as_file().sync_all().map_err(error)?;
        staged.push((temp, dir.join(&file.filename)));
    }
    let mut ids = HashSet::with_capacity(fabric_ids.len() + neo.len());
    for id in fabric_ids.iter().chain(neo.iter().map(|entry| &entry.id)) {
        if !ids.insert(id.as_str()) {
            return Err(CONFLICT.into());
        }
    }
    let _lock = lock(game).map_err(|e| e.to_string())?;
    let reviewed = review(
        game,
        mc,
        &resolution,
        Some(&ids),
        repair,
        required.first(),
        &target,
    )?;
    if constraints(game, repair, &target)? != required || reviewed.digest != digest {
        return Err(CHANGED.into());
    }
    if let Target::NeoForge(platform) = &target {
        crate::mods::validate_neo(&game.join("mods"), neo, None, platform)
            .map_err(|e| e.to_string())?;
    }
    if let Some(old) = reviewed.outgoing {
        crate::swap::replace(game, &old.path, &old.sha512, staged)
    } else {
        publish(staged)
    }
}

pub fn can_undo(game: &Path) -> bool {
    crate::swap::available(game)
}

pub fn undo(game: &Path) -> Result<(), String> {
    let _lock = lock(game).map_err(|e| e.to_string())?;
    crate::swap::undo(game)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::io::Cursor;
    use zip::{ZipWriter, write::SimpleFileOptions};

    const MC: &str = "1.21.11";
    const ROOT: &[&str] = &["Root"];

    fn body(data: &[u8]) -> Response<Body> {
        Response::new(Body::builder().data(data))
    }

    fn catalog<'a>(
        routes: Value,
        download: impl Fn(&str) -> Response<Body> + 'a,
    ) -> impl Fn(&str) -> Result<Response<Body>, ureq::Error> + 'a {
        move |url| {
            let url = Url::parse(url).unwrap();
            assert_eq!(url.scheme(), "https");
            match url.host_str().unwrap() {
                "api.modrinth.com" => {
                    let data = routes
                        .get(url.path())
                        .unwrap_or_else(|| panic!("Unexpected path: {}", url.path()));
                    Ok(body(data.to_string().as_bytes()))
                }
                "cdn.modrinth.com" => Ok(download(url.path())),
                _ => unreachable!(),
            }
        }
    }

    fn record(project: &str, id: &str, data: &[u8], dependencies: Value) -> Value {
        json!({
            "project_id": project, "project_type": "mod", "id": id,
            "status": "listed", "version_type": "release",
            "version_number": "1.0.0",
            "date_published": "2026-06-25T12:00:00Z", "environment": "client_and_server",
            "game_versions": [MC], "loaders": ["fabric"], "dependencies": dependencies,
            "files": [{
                "filename": format!("{id}.jar"), "primary": true, "size": data.len(),
                "hashes": { "sha512": format!("{:x}", Sha512::digest(data)) },
                "url": format!("https://cdn.modrinth.com/data/{project}/versions/{id}/{id}.jar")
            }]
        })
    }

    fn jar(id: &str, version: &str) -> Vec<u8> {
        fabric_jar(json!({"id":id, "version":version}))
    }

    fn fabric_jar(metadata: Value) -> Vec<u8> {
        let mut jar = ZipWriter::new(Cursor::new(Vec::new()));
        jar.start_file("fabric.mod.json", SimpleFileOptions::default())
            .unwrap();
        serde_json::to_writer(&mut jar, &metadata).unwrap();
        jar.finish().unwrap().into_inner()
    }

    fn pair(main: &[u8], lib: &[u8]) -> Value {
        json!({
            "/v2/project/Root/version": [record("Root", "Main", main, json!([
                {"dependency_type":"required", "project_id":"Lib", "version_id":"Pin"}
            ]))],
            "/v2/version/Pin": record("Lib", "Pin", lib, json!([]))
        })
    }

    fn shared(main: &[u8], other: &[u8], lib: &[u8]) -> Value {
        let mut routes = pair(main, lib);
        routes["/v2/project/Other/version"] = json!([record(
            "Other",
            "Second",
            other,
            json!([
                {"dependency_type":"required", "project_id":"Lib"}
            ])
        )]);
        routes
    }

    #[test]
    fn batch_shares_pins_and_downloads_each_release_once() {
        let game = tempfile::tempdir().unwrap();
        let main = jar("main", "1");
        let other = jar("second", "1");
        let lib = jar("library", "1");
        let downloads = std::cell::RefCell::new(Vec::new());
        let request = catalog(shared(&main, &other, &lib), |path| {
            let name = path.rsplit('/').next().unwrap();
            downloads.borrow_mut().push(name.to_owned());
            body(match name {
                "Main.jar" => &main,
                "Second.jar" => &other,
                "Pin.jar" => &lib,
                _ => unreachable!(),
            })
        });
        let projects = ["Other", "Root", "Other"].map(String::from);
        let plan = plan_with(&request, game.path(), &projects, MC, None, Target::Fabric).unwrap();
        assert_eq!(plan.files, ["Second.jar", "Main.jar", "Pin.jar"]);
        assert_eq!(
            plan.edges,
            [
                ("Second.jar".into(), "Pin.jar".into()),
                ("Main.jar".into(), "Pin.jar".into()),
            ]
        );
        assert!(downloads.borrow().is_empty());
        install_with(
            &request,
            game.path(),
            &projects,
            MC,
            &plan.digest,
            None,
            Target::Fabric,
        )
        .unwrap();
        assert_eq!(*downloads.borrow(), plan.files);
        let dir = game.path().join("mods");
        assert_eq!(fs::read(dir.join("Main.jar")).unwrap(), main);
        assert_eq!(fs::read(dir.join("Second.jar")).unwrap(), other);
        assert_eq!(fs::read(dir.join("Pin.jar")).unwrap(), lib);
    }

    #[test]
    fn batch_rejects_conflicting_pins_incompatibilities_and_root_downgrades() {
        let game = tempfile::tempdir().unwrap();
        for edge in [
            json!({"dependency_type":"required", "project_id":"Lib", "version_id":"Different"}),
            json!({"dependency_type":"incompatible", "project_id":"Root"}),
        ] {
            let mut routes = shared(b"main", b"other", b"lib");
            routes["/v2/project/Other/version"][0]["dependencies"] = json!([edge]);
            routes["/v2/version/Different"] = record("Lib", "Different", b"different", json!([]));
            let request = catalog(routes, |_| unreachable!());
            for roots in [["Root", "Other"], ["Other", "Root"]] {
                assert_eq!(
                    plan_with(&request, game.path(), &roots, MC, None, Target::Fabric).unwrap_err(),
                    CONFLICT
                );
            }
        }
        let mut routes = pair(b"main", b"lib");
        routes["/v2/project/Lib/version"] = json!([record("Lib", "New", b"new", json!([]))]);
        let request = catalog(routes, |_| unreachable!());
        assert_eq!(
            plan_with(
                &request,
                game.path(),
                &["Root", "Lib"],
                MC,
                None,
                Target::Fabric
            )
            .unwrap_err(),
            CONFLICT
        );
        assert!(!game.path().join("mods").exists());
    }

    #[test]
    fn batch_digest_binds_explicit_roots_even_for_the_same_dependency_graph() {
        let game = tempfile::tempdir().unwrap();
        let mut routes = pair(b"main", b"lib");
        routes["/v2/project/Lib/version"] = json!([routes["/v2/version/Pin"]]);
        let request = catalog(routes, |_| unreachable!());
        let roots = ["Root", "Lib"];
        let single = plan_with(&request, game.path(), ROOT, MC, None, Target::Fabric).unwrap();
        let batch = plan_with(&request, game.path(), &roots, MC, None, Target::Fabric).unwrap();
        assert_eq!(single.files, batch.files);
        assert_eq!(single.edges, batch.edges);
        assert_eq!(
            install_with(
                &request,
                game.path(),
                &roots,
                MC,
                &single.digest,
                None,
                Target::Fabric
            )
            .unwrap_err(),
            CHANGED
        );
        assert!(!game.path().join("mods").exists());
    }

    #[test]
    fn batch_checks_all_project_ids_and_mod_jar_boundaries_before_downloading() {
        let game = tempfile::tempdir().unwrap();
        let plan = |request: &Request<'_>, projects: &[&str]| {
            plan_with(request, game.path(), projects, MC, None, Target::Fabric)
        };
        let no_request = |_: &str| unreachable!();
        assert_eq!(plan(&no_request, &[]).unwrap_err(), INVALID);
        assert_eq!(plan(&no_request, &["Root", "../bad"]).unwrap_err(), INVALID);
        assert_eq!(
            plan(&no_request, &["Root"; MAX_FILES + 1]).unwrap_err(),
            LIMIT
        );
        for kind in ["modpack", "plugin", "archive"] {
            let mut routes = shared(b"main", b"other", b"lib");
            let release = &mut routes["/v2/project/Other/version"][0];
            match kind {
                "modpack" => release["project_type"] = json!(kind),
                "plugin" => {
                    release["project_type"] = Value::Null;
                    routes["/v2/project/Other"] = json!({"id":"Other", "project_type":kind});
                }
                _ => {
                    release["files"][0]["filename"] = json!("Second.zip");
                    release["files"][0]["url"] =
                        json!("https://cdn.modrinth.com/data/Other/versions/Second/Second.zip");
                }
            }
            let request = catalog(routes, |_| unreachable!());
            assert!(plan(&request, &["Root", "Other"]).is_err());
        }
        assert!(!game.path().join("mods").exists());
    }

    #[test]
    fn batch_offline_or_invalid_later_jar_keeps_existing_files_and_publishes_nothing() {
        let main = jar("main", "1");
        let lib = jar("library", "1");
        for other in [
            None,
            Some(b"not a jar".to_vec()),
            Some(fabric_jar(
                json!({"id":"second", "version":"1", "environment":"server"}),
            )),
            Some(fabric_jar(
                json!({"id":"second", "version":"1", "provides":["main"]}),
            )),
        ] {
            let game = tempfile::tempdir().unwrap();
            let dir = game.path().join("mods");
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("existing.jar"), &lib).unwrap();
            let routes = shared(&main, other.as_deref().unwrap_or(b"offline"), &lib);
            let request = catalog(routes, |path| {
                assert!(!dir.join("Main.jar").exists());
                if path.ends_with("/Main.jar") {
                    body(&main)
                } else {
                    assert!(path.ends_with("/Second.jar"));
                    body(other.as_ref().unwrap())
                }
            });
            let roots = ["Root", "Other"];
            let plan = plan_with(&request, game.path(), &roots, MC, None, Target::Fabric).unwrap();
            assert_eq!(plan.files, ["Main.jar", "Second.jar"]);
            let apply = |request: &Request<'_>| {
                install_with(
                    request,
                    game.path(),
                    &roots,
                    MC,
                    &plan.digest,
                    None,
                    Target::Fabric,
                )
            };
            if other.is_none() {
                let offline = || ureq::Error::Io(io::Error::other("offline"));
                assert_eq!(
                    apply(&|_| Err(offline())).unwrap_err(),
                    "Could not reach Modrinth"
                );
                let interrupted = |url: &str| {
                    if url.ends_with("/Second.jar") {
                        return Err(offline());
                    }
                    request(url)
                };
                assert_eq!(
                    apply(&interrupted).unwrap_err(),
                    "Second.jar: Could not reach Modrinth"
                );
            } else {
                assert!(apply(&request).is_err());
            }
            assert_eq!(fs::read(dir.join("existing.jar")).unwrap(), lib);
            assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
        }
    }

    const MISSING: &str = "Mod 'Alpine' (alpine) 1.0 requires version 2.0.0 or later of 'Snow' (snow), which is missing!";

    #[test]
    fn repair_keys_bind_each_mod_to_the_same_report() {
        let mut keys = RepairKeys::new("abc");
        let digest = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        assert_eq!(keys.key("snow"), format!("snow:{digest}"));
        assert_eq!(keys.key("rain"), format!("rain:{digest}"));
        assert_ne!(keys.key("snow"), RepairKeys::new("abc\n").key("snow"));
    }

    #[test]
    fn repair_uses_matching_root_and_preserves_pinned_children() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let log = game.join("launcher.log");
        fs::write(&log, MISSING).unwrap();
        let key = RepairKeys::new(MISSING).key("snow");
        let root = jar("snow", "2.1.0+mc1.21.11");
        let lib = jar("library", "1.0.0");
        let mut routes = pair(&root, &lib);
        let versions = routes["/v2/project/Root/version"].as_array_mut().unwrap();
        versions[0]["version_number"] = json!("2.1.0+mc1.21.11");
        let mut newest = record("Root", "Latest", &root, json!([]));
        newest["date_published"] = json!("2026-09-01T00:00:00Z");
        versions.push(newest);
        let request = catalog(routes, |path| {
            body(if path.ends_with("Main.jar") {
                &root
            } else {
                &lib
            })
        });
        let plan = plan_with(&request, game, ROOT, MC, Some(&key), Target::Fabric).unwrap();
        assert_eq!(plan.files, ["Main.jar", "Pin.jar"]);
        assert_eq!(plan.releases[0].1, "2.1.0+mc1.21.11");
        fs::write(&log, format!("{MISSING}\nnew session")).unwrap();
        assert_eq!(
            install_with(
                &request,
                game,
                ROOT,
                MC,
                &plan.digest,
                Some(&key),
                Target::Fabric
            )
            .unwrap_err(),
            CHANGED
        );
        assert!(!game.join("mods").exists());
        fs::write(&log, MISSING).unwrap();
        install_with(
            &request,
            game,
            ROOT,
            MC,
            &plan.digest,
            Some(&key),
            Target::Fabric,
        )
        .unwrap();
        assert_eq!(fs::read(game.join("mods/Main.jar")).unwrap(), root);
        assert_eq!(fs::read(game.join("mods/Pin.jar")).unwrap(), lib);
        fs::remove_file(game.join("mods/Pin.jar")).unwrap();
        assert!(plan_with(&request, game, ROOT, MC, Some(&key), Target::Fabric).is_err());
    }

    #[test]
    fn replace_only_reviewed_jar_and_undo_all_new_files() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let dir = game.join("mods");
        fs::create_dir(&dir).unwrap();
        let log = "Mod 'Rain' (rain) 1 requires version 2 of mod 'Snow' (snow), but only the wrong version is present: 1!";
        fs::write(game.join("launcher.log"), log).unwrap();
        let key = RepairKeys::new(log).key("snow");
        let old = jar("snow", "1");
        let path = dir.join("original.jar");
        fs::write(&path, &old).unwrap();
        let root = jar("snow", "2");
        let lib = jar("dep", "1");
        let mut routes = pair(&root, &lib);
        routes["/v2/project/Root/version"][0]["version_number"] = json!("2");
        let request = catalog(routes, |p| {
            body(if p.ends_with("Main.jar") { &root } else { &lib })
        });
        let plan = plan_with(&request, game, ROOT, MC, Some(&key), Target::Fabric).unwrap();
        assert_eq!(plan.replacing.as_deref(), Some("original.jar"));
        let apply = || {
            install_with(
                &request,
                game,
                ROOT,
                MC,
                &plan.digest,
                Some(&key),
                Target::Fabric,
            )
        };
        fs::write(dir.join("dup.jar"), &old).unwrap();
        assert!(apply().is_err());
        fs::remove_file(dir.join("dup.jar")).unwrap();
        let renamed = dir.join("renamed.jar");
        fs::rename(&path, &renamed).unwrap();
        assert!(apply().is_err());
        fs::rename(&renamed, &path).unwrap();
        let mut changed = old.clone();
        changed.extend_from_slice(b"modified");
        fs::write(&path, &changed).unwrap();
        assert!(apply().is_err());
        assert_eq!(fs::read(&path).unwrap(), changed);
        fs::write(&path, &old).unwrap();
        apply().unwrap();
        assert!(!path.exists());
        assert_eq!(fs::read(dir.join("Main.jar")).unwrap(), root);
        assert!(can_undo(game));
        undo(game).unwrap();
        assert_eq!(fs::read(path).unwrap(), old);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
    }

    #[test]
    fn repair_checks_root_metadata_not_catalog_or_transitive_ids() {
        for root in [jar("other", "2.0.0"), jar("snow", "1.9.0")] {
            let tmp = tempfile::tempdir().unwrap();
            let game = tmp.path();
            fs::write(game.join("launcher.log"), MISSING).unwrap();
            let key = RepairKeys::new(MISSING).key("snow");
            let child = jar("snow", "2.0.0");
            let mut routes = pair(&root, &child);
            routes["/v2/project/Root/version"][0]["version_number"] = json!("2.0.0");
            let request = catalog(routes, |path| {
                body(if path.ends_with("Main.jar") {
                    &root
                } else {
                    &child
                })
            });
            let plan = plan_with(&request, game, ROOT, MC, Some(&key), Target::Fabric).unwrap();
            assert_ne!(
                plan.digest,
                plan_with(&request, game, ROOT, MC, None, Target::Fabric)
                    .unwrap()
                    .digest
            );
            let error = install_with(
                &request,
                game,
                ROOT,
                MC,
                &plan.digest,
                Some(&key),
                Target::Fabric,
            )
            .unwrap_err();
            assert!(error.contains("Fabric ID"));
            assert!(fs::read_dir(game.join("mods")).unwrap().next().is_none());
        }
    }

    #[test]
    fn search_encodes_literal_input_and_checks_client_fabric_hits() {
        let query = "C++ & a=1% #中文";
        let mc = "1.21+build\"2";
        let projects = search_with(&|url| {
            let url = Url::parse(url).unwrap();
            assert_eq!(url.origin().ascii_serialization(), "https://api.modrinth.com");
            assert_eq!(url.path(), "/v2/search");
            let params: HashMap<_, _> = url.query_pairs().collect();
            assert_eq!(params["query"], query);
            let facets: Value = serde_json::from_str(&params["facets"]).unwrap();
            assert_eq!(facets, json!([["project_type:mod"], ["categories:fabric"], [format!("versions:{mc}")], ["client_side:required", "client_side:optional"]]));
            let hit = |id, side, loader| json!({
                "project_id": id, "project_type": "mod", "title":"Sample", "description":"A mod",
                "categories": [loader], "versions": [mc], "client_side": side
            });
            Ok(body(json!({"hits":[
                hit("Root", "required", "fabric"), hit("Root", "optional", "fabric"),
                hit("Server", "unsupported", "fabric"), hit("Other", "optional", "forge"),
                hit("../invalid", "optional", "fabric")
            ]}).to_string().as_bytes()))
        }, query, mc, Target::Fabric).unwrap();
        assert_eq!(
            projects,
            [Project {
                id: "Root".into(),
                title: "Sample".into(),
                description: "A mod".into()
            }]
        );
    }

    const NEO_MC: &str = "26.4.1";
    const NEO_VERSION: &str = "26.4.1.7-beta";

    fn neo_target(version: &str) -> Target {
        Target::NeoForge(crate::mods::NeoForge {
            minecraft: NEO_MC.into(),
            version: version.into(),
        })
    }

    fn neo_pair(main: &[u8], lib: &[u8]) -> Value {
        let mut routes = pair(main, lib);
        let set_platform = |release: &mut Value| {
            release["game_versions"] = json!([NEO_MC]);
            release["loaders"] = json!(["neoforge"]);
        };
        set_platform(&mut routes["/v2/project/Root/version"][0]);
        set_platform(&mut routes["/v2/version/Pin"]);
        routes
    }

    #[test]
    fn neoforge_search_filters_the_request_and_results() {
        let projects = search_with(&|url| {
            let url = Url::parse(url).unwrap();
            let params: HashMap<_, _> = url.query_pairs().collect();
            let facets: Value = serde_json::from_str(&params["facets"]).unwrap();
            assert_eq!(facets[1], json!(["categories:neoforge"]));
            assert_eq!(facets[2], json!([format!("versions:{NEO_MC}")]));
            let hit = |id: &str| json!({
                "project_id": id, "project_type": "mod", "title":"Sample", "description":"A mod",
                "categories": [id], "versions": [NEO_MC], "client_side": "required"
            });
            Ok(body(json!({"hits":[hit("fabric"), hit("forge"), hit("neoforge")]}).to_string().as_bytes()))
        }, "sample", NEO_MC, neo_target(NEO_VERSION)).unwrap();
        assert_eq!(projects.len(), 1);
        assert_eq!(projects[0].id, "neoforge");
    }

    #[test]
    fn loader_scopes_pins_reviews_and_log_repairs() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let mut routes = neo_pair(b"root", b"lib");
        routes["/v2/project/Root/version"][0]["loaders"] = json!(["fabric", "neoforge"]);
        routes["/v2/version/Pin"]["loaders"] = json!(["fabric"]);
        let fabric_pin = catalog(routes.clone(), |_| unreachable!());
        let target = || neo_target(NEO_VERSION);
        let error = plan_with(&fabric_pin, game, ROOT, NEO_MC, None, target()).unwrap_err();
        assert!(error.contains("NeoForge release for Pin"));
        routes["/v2/version/Pin"]["loaders"] = json!(["fabric", "neoforge"]);
        let request = catalog(routes, |_| unreachable!());
        let fabric = plan_with(&request, game, ROOT, NEO_MC, None, Target::Fabric).unwrap();
        let neo = plan_with(&request, game, ROOT, NEO_MC, None, target()).unwrap();
        assert_ne!(fabric.digest, neo.digest);
        for (digest, loader) in [
            (&fabric.digest, target()),
            (&neo.digest, neo_target("26.4.1.8-beta")),
        ] {
            assert_eq!(
                install_with(&request, game, ROOT, NEO_MC, digest, None, loader).unwrap_err(),
                CHANGED
            );
        }
        fs::write(game.join("launcher.log"), MISSING).unwrap();
        let key = RepairKeys::new(MISSING).key("snow");
        assert_eq!(
            plan_with(&request, game, ROOT, NEO_MC, Some(&key), target()).unwrap_err(),
            CHANGED
        );
        assert_eq!(
            install_with(
                &request,
                game,
                ROOT,
                NEO_MC,
                &neo.digest,
                Some(&key),
                target()
            )
            .unwrap_err(),
            CHANGED
        );
    }

    fn neo_jar(ids: &[&str]) -> Vec<u8> {
        let mut jar = ZipWriter::new(Cursor::new(Vec::new()));
        jar.start_file("META-INF/neoforge.mods.toml", SimpleFileOptions::default())
            .unwrap();
        writeln!(
            jar,
            "modLoader=\"javafml\"\nloaderVersion=\"[4,)\"\nlicense=\"MIT\""
        )
        .unwrap();
        for id in ids {
            writeln!(
                jar,
                "[[mods]]\nmodId=\"{id}\"\nversion=\"1.0.0\"\ndisplayName=\"{id}\""
            )
            .unwrap();
            writeln!(
                jar,
                "[[dependencies.{id}]]\nmodId='minecraft'\nversionRange='[{NEO_MC}]'\n\
                 [[dependencies.{id}]]\nmodId='neoforge'\nversionRange='[{NEO_VERSION}]'"
            )
            .unwrap();
        }
        jar.finish().unwrap().into_inner()
    }

    #[test]
    fn neoforge_rejects_an_incompatible_jar_even_when_the_catalog_matches() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let main = neo_jar(&["main"]);
        let lib = neo_jar(&["library"]);
        let request = catalog(neo_pair(&main, &lib), |_| body(&main));
        let target = neo_target("26.4.1.8-beta");
        let plan = plan_with(&request, game, ROOT, NEO_MC, None, target.clone()).unwrap();
        let error =
            install_with(&request, game, ROOT, NEO_MC, &plan.digest, None, target).unwrap_err();
        assert!(error.contains("requires neoforge [26.4.1.7-beta] (found 26.4.1.8-beta)"));
        assert!(fs::read_dir(game.join("mods")).unwrap().next().is_none());
    }

    #[test]
    fn neoforge_installs_multi_mod_jars_and_checks_secondary_ids_before_publication() {
        let main = neo_jar(&["main", "shared"]);
        for (lib, existing, success) in [
            (neo_jar(&["library"]), None, true),
            (neo_jar(&["library", "shared"]), None, false),
            (
                neo_jar(&["library"]),
                Some(neo_jar(&["other", "shared"])),
                false,
            ),
            (jar("library", "1"), None, false),
        ] {
            let tmp = tempfile::tempdir().unwrap();
            let game = tmp.path();
            let dir = game.join("mods");
            fs::create_dir(&dir).unwrap();
            if let Some(old) = &existing {
                fs::write(dir.join("local.jar.disabled"), old).unwrap();
            }
            let request = catalog(neo_pair(&main, &lib), |path| {
                body(if path.ends_with("Main.jar") {
                    &main
                } else {
                    &lib
                })
            });
            let target = neo_target(NEO_VERSION);
            let plan = plan_with(&request, game, ROOT, NEO_MC, None, target.clone()).unwrap();
            let result = install_with(&request, game, ROOT, NEO_MC, &plan.digest, None, target);
            if success {
                result.unwrap();
                assert_eq!(fs::read(dir.join("Main.jar")).unwrap(), main);
                assert_eq!(fs::read(dir.join("Pin.jar")).unwrap(), lib);
            } else {
                assert!(result.is_err());
                assert_eq!(
                    fs::read_dir(dir).unwrap().count(),
                    usize::from(existing.is_some())
                );
            }
        }
    }

    #[test]
    fn exact_pins_supersede_floating_releases_and_drop_their_private_dependencies() {
        let mut core = record("Core", "Shared", b"core", json!([]));
        core["environment"] = Value::Null;
        let mut beta = record("Root", "Beta", b"beta", json!([]));
        beta["version_type"] = json!("beta");
        let request = catalog(
            json!({
                "/v2/project/Root/version":[beta, record("Root", "Main", b"root", json!([
                    {"dependency_type":"required","project_id":"Lib"},
                    {"dependency_type":"required","project_id":"Bridge"},
                    {"dependency_type":"optional","project_id":"Skip"},
                    {"dependency_type":"embedded","project_id":"Embedded"}
                ]))],
                "/v2/project/Lib/version":[record("Lib", "New", b"new", json!([
                    {"dependency_type":"required","project_id":"Obsolete"}
                ]))],
                "/v2/project/Bridge/version":[record("Bridge", "Other", b"other", json!([
                    {"dependency_type":"required","version_id":"Pin"},
                    {"dependency_type":"required","project_id":"Core"}
                ]))],
                "/v2/version/Pin":record("Lib", "Pin", b"pin", json!([
                    {"dependency_type":"required","version_id":"Main"},
                    {"dependency_type":"required","project_id":"Core"}
                ])),
                "/v2/project/Core/version":[core],
                "/v2/project/Core":{"id":"Core","project_type":"mod","client_side":"optional"}
            }),
            |_| unreachable!(),
        );
        let game = tempfile::tempdir().unwrap();
        let plan = plan_with(&request, game.path(), ROOT, MC, None, Target::Fabric).unwrap();
        assert_eq!(
            plan.files,
            ["Main.jar", "Other.jar", "Shared.jar", "Pin.jar"]
        );
        assert_eq!(
            plan.edges,
            [
                ("Main.jar", "Pin.jar"),
                ("Main.jar", "Other.jar"),
                ("Other.jar", "Pin.jar"),
                ("Other.jar", "Shared.jar"),
                ("Pin.jar", "Main.jar"),
                ("Pin.jar", "Shared.jar"),
            ]
            .map(|(parent, child)| (parent.to_owned(), child.to_owned()))
        );
        assert!(!game.path().join("mods").exists());
    }

    #[test]
    fn edges_include_installed_releases_once_as_both_parent_and_child() {
        let game = tempfile::tempdir().unwrap();
        let dir = game.path().join("mods");
        fs::create_dir(&dir).unwrap();
        let lib = jar("library", "1");
        fs::write(dir.join("local.jar"), &lib).unwrap();
        let mut routes = pair(b"main", &lib);
        routes["/v2/project/Root/version"][0]["dependencies"]
            .as_array_mut()
            .unwrap()
            .push(json!({"dependency_type":"required", "project_id":"Lib"}));
        routes["/v2/version/Pin"]["dependencies"] =
            json!([{"dependency_type":"required", "project_id":"Root"}]);
        let request = catalog(routes, |_| unreachable!());
        let plan = plan_with(&request, game.path(), ROOT, MC, None, Target::Fabric).unwrap();
        assert_eq!(plan.files, ["Main.jar"]);
        assert_eq!(
            plan.edges,
            [
                ("Main.jar".to_owned(), "Pin.jar".to_owned()),
                ("Pin.jar".to_owned(), "Main.jar".to_owned()),
            ]
        );
    }

    #[test]
    fn rejects_conflicting_or_unsatisfied_requirements() {
        for edge in [
            json!({"dependency_type":"required", "project_id":"Lib", "version_id":"Other"}),
            json!({"dependency_type":"required", "project_id":"Wrong", "version_id":"Pin"}),
            json!({"dependency_type":"incompatible", "project_id":"Lib"}),
            json!({"dependency_type":"incompatible", "version_id":"Pin"}),
            json!({"dependency_type":"required"}),
        ] {
            let mut routes = pair(b"root", b"lib");
            routes["/v2/project/Root/version"][0]["dependencies"]
                .as_array_mut()
                .unwrap()
                .push(edge);
            routes["/v2/version/Other"] = record("Lib", "Other", b"other", json!([]));
            let request = catalog(routes, |_| unreachable!());
            assert!(resolve(&request, ROOT, MC, &[], &Target::Fabric).is_err());
        }
        for (key, value) in [
            ("loaders", json!(["forge"])),
            ("game_versions", json!(["1.20"])),
            ("environment", json!("server_only")),
            ("id", json!("Other")),
            ("status", json!("draft")),
            ("version_type", json!("beta")),
        ] {
            let mut routes = pair(b"root", b"lib");
            routes["/v2/version/Pin"][key] = value;
            assert!(
                resolve(
                    &catalog(routes, |_| unreachable!()),
                    ROOT,
                    MC,
                    &[],
                    &Target::Fabric
                )
                .is_err()
            );
        }
    }

    #[test]
    fn validates_cdn_authority_path_name_size_and_hash() {
        let mut file: Artifact =
            serde_json::from_value(record("Root", "V", b"data", json!([]))["files"][0].take())
                .unwrap();
        let base = "https://cdn.modrinth.com/data/Root/versions/V/";
        file.filename = "Fabric + UI.jar".into();
        file.url = format!("{base}Fabric%20%2B%20UI.jar");
        assert!(file.valid("Root", "V"));
        file.filename = "V.jar".into();
        for url in [
            "http://cdn.modrinth.com/data/Root/versions/V/V.jar",
            "https://cdn.modrinth.com.example.org/data/Root/versions/V/V.jar",
            "https://cdn.modrinth.com:444/data/Root/versions/V/V.jar",
            "https://cdn.modrinth.com/data/Other/versions/V/V.jar",
            "https://cdn.modrinth.com/data/Root/versions/V/a/../V.jar",
            "https://cdn.modrinth.com/data/Root/versions/V/%2e%2e%2fV.jar",
            "https://cdn.modrinth.com/data/Root/versions/V/V.jar?forward",
        ] {
            file.url = url.into();
            assert!(!file.valid("Root", "V"));
        }
        for name in [
            "../V.jar",
            "x\\y.jar",
            "C:V.jar",
            ".V.jar",
            "V.jar.disabled",
            "nul.jar",
        ] {
            file.filename = name.into();
            file.url = format!("{base}{name}");
            assert!(!file.valid("Root", "V"));
        }
        file.filename = "V.jar".into();
        file.url = format!("{base}V.jar");
        file.size = MAX_JAR + 1;
        assert!(!file.valid("Root", "V"));
        file.size = 4;
        file.hashes.sha512 = "g".repeat(128);
        assert!(!file.valid("Root", "V"));
    }

    #[test]
    fn install_rechecks_the_review_and_reuses_only_verified_enabled_dependencies() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path();
        let dir = game.join("mods");
        let main = jar("main", "1");
        let lib = jar("library", "2");
        let request = catalog(pair(&main, &lib), |path| {
            assert!(path.ends_with("/Main.jar"));
            body(&main)
        });
        let initial = plan_with(&request, game, ROOT, MC, None, Target::Fabric).unwrap();
        assert_eq!(initial.files, ["Main.jar", "Pin.jar"]);
        let changed = catalog(pair(&jar("main", "2"), &lib), |_| unreachable!());
        assert_eq!(
            install_with(
                &changed,
                game,
                ROOT,
                MC,
                &initial.digest,
                None,
                Target::Fabric
            )
            .unwrap_err(),
            CHANGED
        );
        assert!(!dir.exists());
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("local.jar"), &lib).unwrap();
        assert_eq!(
            install_with(
                &request,
                game,
                ROOT,
                MC,
                &initial.digest,
                None,
                Target::Fabric
            )
            .unwrap_err(),
            CHANGED
        );
        let reviewed = plan_with(&request, game, ROOT, MC, None, Target::Fabric).unwrap();
        assert_eq!(reviewed.files, ["Main.jar"]);
        fs::write(dir.join("broken.jar.disabled"), b"broken").unwrap();
        install_with(
            &request,
            game,
            ROOT,
            MC,
            &reviewed.digest,
            None,
            Target::Fabric,
        )
        .unwrap();
        assert_eq!(fs::read(dir.join("Main.jar")).unwrap(), main);
        assert_eq!(fs::read(dir.join("local.jar")).unwrap(), lib);
        assert_eq!(
            fs::read(dir.join("broken.jar.disabled")).unwrap(),
            b"broken"
        );
        assert_eq!(fs::read_dir(dir).unwrap().count(), 3);
    }

    #[test]
    fn stages_the_entire_batch_before_publication_and_cleans_up_bad_streams() {
        let main = jar("main", "1");
        let lib = jar("library", "1");
        for mode in ["redirect", "short", "long", "corrupt", "ok"] {
            let root = tempfile::tempdir().unwrap();
            let dir = root.path().join("mods");
            let request = catalog(pair(&main, &lib), |path| {
                if path.ends_with("/Main.jar") {
                    return body(&main);
                }
                assert!(!dir.join("Main.jar").exists());
                match mode {
                    "redirect" => Response::builder()
                        .status(302)
                        .body(Body::builder().data(lib.as_slice()))
                        .unwrap(),
                    "short" => body(&lib[1..]),
                    "long" => body(&[lib.as_slice(), &[0]].concat()),
                    "corrupt" => body(&vec![0; lib.len()]),
                    _ => body(&lib),
                }
            });
            let plan = plan_with(&request, root.path(), ROOT, MC, None, Target::Fabric).unwrap();
            let result = install_with(
                &request,
                root.path(),
                ROOT,
                MC,
                &plan.digest,
                None,
                Target::Fabric,
            );
            if mode == "ok" {
                result.unwrap();
                assert_eq!(fs::read(dir.join("Main.jar")).unwrap(), main);
                assert_eq!(fs::read(dir.join("Pin.jar")).unwrap(), lib);
            } else {
                assert!(result.is_err());
                assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
            }
        }
    }

    #[test]
    fn checks_metadata_ids_in_staged_and_existing_jars_even_under_other_names() {
        let main = jar("main", "1");
        for (existing, lib) in [
            (None, jar("main", "2")),
            (None, b"not a jar".to_vec()),
            (Some("renamed.jar"), jar("library", "2")),
            (Some("other.jar.disabled"), jar("library", "2")),
        ] {
            let root = tempfile::tempdir().unwrap();
            let dir = root.path().join("mods");
            fs::create_dir(&dir).unwrap();
            let old = jar("library", "1");
            if let Some(name) = existing {
                fs::write(dir.join(name), &old).unwrap();
            }
            let request = catalog(pair(&main, &lib), |path| {
                body(if path.ends_with("/Main.jar") {
                    &main
                } else {
                    &lib
                })
            });
            let plan = plan_with(&request, root.path(), ROOT, MC, None, Target::Fabric).unwrap();
            assert!(
                install_with(
                    &request,
                    root.path(),
                    ROOT,
                    MC,
                    &plan.digest,
                    None,
                    Target::Fabric
                )
                .is_err()
            );
            assert_eq!(
                fs::read_dir(&dir).unwrap().count(),
                usize::from(existing.is_some())
            );
            if let Some(name) = existing {
                assert_eq!(fs::read(dir.join(name)).unwrap(), old);
            }
        }
    }

    #[test]
    fn late_collision_rolls_back_only_new_files() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        let first = dir.join("Main.jar");
        let second = dir.join("Pin.jar");
        let staged =
            [&first, &second].map(|path| (NamedTempFile::new_in(dir).unwrap(), path.clone()));
        fs::write(&second, b"existing").unwrap();
        assert!(publish(staged.into()).is_err());
        assert!(!first.exists());
        assert_eq!(fs::read(&second).unwrap(), b"existing");
        assert_eq!(fs::read_dir(dir).unwrap().count(), 1);
    }

    #[cfg(unix)]
    #[test]
    fn does_not_follow_linked_mod_directories_or_jar_files() {
        use std::os::unix::fs::symlink;
        let game = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let request = catalog(pair(b"root", b"lib"), |_| unreachable!());
        let dir = game.path().join("mods");
        symlink(outside.path(), &dir).unwrap();
        assert!(plan_with(&request, game.path(), ROOT, MC, None, Target::Fabric).is_err());
        fs::remove_file(&dir).unwrap();
        fs::create_dir(&dir).unwrap();
        symlink(outside.path().join("missing"), dir.join("other.jar")).unwrap();
        assert!(plan_with(&request, game.path(), ROOT, MC, None, Target::Fabric).is_err());
    }
}
