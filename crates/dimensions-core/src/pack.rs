use std::{
    collections::{BTreeMap, HashMap, HashSet},
    fs::{self, File},
    io::{self, Cursor, Read, Write},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

use serde::Deserialize;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha512};
use tempfile::{Builder, TempPath};
use ureq::{Agent, Body};
use zip::ZipArchive;

use crate::curseforge::{self, Reference};
#[cfg(test)]
use crate::library;
use crate::library::{Creation, Instance, Loader};

mod catalog;
mod payload;
pub use payload::Progress;
mod manifest;
#[cfg(test)]
mod manifest_tests;
pub use catalog::{
    Details, Filters, PackOptions, PackPage, PackProject, PackRelease, PackTag, fetch,
    modpack_details, modpack_filters, releases, search_modpacks, search_modpacks_page,
};
pub use catalog::{content_releases, fetch_content, search_content, search_content_page};

pub(crate) const MIB: u64 = 1024 * 1024;
pub(crate) const MAX_ARCHIVE: u64 = 256 * MIB;
const INDEX: &str = "modrinth.index.json";

#[derive(Debug)]
pub struct Review {
    pub name: String,
    pub version: String,
    pub loader: Loader,
    pub required: Vec<String>,
    pub optional: Vec<String>,
    pub overrides: Vec<String>,
    pub digest: String,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Index {
    format_version: u32,
    game: String,
    name: String,
    version_id: String,
    dependencies: Dependencies,
    files: Vec<Download>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Dependencies {
    minecraft: String,
    #[serde(rename = "fabric-loader", default, deserialize_with = "loader_version")]
    fabric: Option<String>,
    #[serde(rename = "quilt-loader", default, deserialize_with = "loader_version")]
    quilt: Option<String>,
    #[serde(default, deserialize_with = "loader_version")]
    forge: Option<String>,
    #[serde(default, deserialize_with = "loader_version")]
    neoforge: Option<String>,
}

// A missing loader means vanilla; an explicit null is not a version.
fn loader_version<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    String::deserialize(d).map(Some)
}

impl Dependencies {
    fn resolve(self) -> io::Result<(String, Loader)> {
        if !crate::manifest::supported_id(&self.minecraft) {
            return Err(io::Error::other("Unsupported Minecraft version"));
        }
        let loader = match (self.fabric, self.quilt, self.forge, self.neoforge) {
            (None, None, None, None) => Loader::Vanilla,
            (Some(v), None, None, None) if crate::fabric::valid_loader(&v) => Loader::Fabric(v),
            (None, Some(v), None, None) if crate::quilt::valid_loader(&v) => Loader::Quilt(v),
            (None, None, None, Some(v)) if crate::neo::valid_version(&self.minecraft, &v) => {
                Loader::NeoForge(v)
            }
            (None, None, Some(v), None) => {
                let coordinate = format!("{}-{v}", self.minecraft);
                if !crate::forge::pinned(&self.minecraft, &coordinate) {
                    return Err(io::Error::other("Unsupported Forge version"));
                }
                Loader::Forge(coordinate)
            }
            _ => return Err(io::Error::other("Unsupported mod loader version")),
        };
        Ok((self.minecraft, loader))
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Download {
    path: String,
    file_size: u64,
    hashes: Hashes,
    downloads: Vec<String>,
    env: Option<Environment>,
}

#[derive(Deserialize)]
struct Hashes {
    sha1: String,
    sha512: String,
}

#[derive(Deserialize)]
struct Environment {
    client: Side,
    #[serde(rename = "server")]
    _server: Option<Side>,
}

#[derive(Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Side {
    Required,
    Optional,
    Unsupported,
}

struct Plan<'a> {
    archive: ZipArchive<Cursor<&'a [u8]>>,
    name: String,
    version: String,
    loader: Loader,
    overrides: BTreeMap<&'a str, usize>,
    // CurseForge target names are only known after authorization at install time.
    unresolved: Option<Names<'a>>,
}

enum Files {
    Modrinth(Vec<Download>),
    CurseForge {
        files: Vec<Reference>,
        overrides: String,
    },
}

pub(crate) trait Payload {
    fn path(&self) -> &str;
    fn size(&self) -> u64;
    fn key(&self) -> String;
    fn urls(&self) -> &[String];
    fn verify(&self, input: impl Read, output: impl Write, cancel: &AtomicBool) -> io::Result<()>;
}

pub fn inspect(path: &Path) -> Result<Review, String> {
    let cancel = AtomicBool::new(false);
    let (bytes, digest) = snapshot(path, &cancel).map_err(|e| e.to_string())?;
    let (plan, files) = plan(&bytes, &cancel).map_err(|e| e.to_string())?;
    let mut review = Review {
        name: plan.name,
        version: plan.version,
        loader: plan.loader,
        required: Vec::new(),
        optional: Vec::new(),
        overrides: plan.overrides.into_keys().map(str::to_owned).collect(),
        digest,
    };
    let mut add = |optional, name| {
        if optional {
            review.optional.push(name);
        } else {
            review.required.push(name);
        }
    };
    match files {
        Files::Modrinth(files) => {
            for file in files {
                add(file.optional(), file.path);
            }
        }
        // Local review stays offline. The reviewed project/file pairs are immutable pins.
        Files::CurseForge { files, .. } => {
            for file in files {
                add(!file.required, file.label());
            }
        }
    }
    Ok(review)
}

pub fn install(
    root: &Path,
    path: &Path,
    digest: &str,
    name: String,
    selected: Vec<String>,
    cancel: &AtomicBool,
    progress: &dyn Fn(usize, usize),
) -> Result<Instance, String> {
    install_with_layout(
        root,
        path,
        digest,
        name,
        selected,
        cancel,
        &|p| progress(p.done, p.total),
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn install_with_layout(
    root: &Path,
    path: &Path,
    digest: &str,
    name: String,
    selected: Vec<String>,
    cancel: &AtomicBool,
    progress: &dyn Fn(Progress<'_>),
    icon: Option<String>,
    group: Option<String>,
) -> Result<Instance, String> {
    install_with(
        root,
        (path, digest),
        Creation::new(name, icon, group)?,
        selected,
        cancel,
        progress,
        crate::prepare_instance,
    )
}

fn install_with(
    root: &Path,
    (path, digest): (&Path, &str),
    target: Creation,
    selected: Vec<String>,
    cancel: &AtomicBool,
    progress: &dyn Fn(Progress<'_>),
    prepare: impl FnOnce(&Path, &str, &Loader) -> Result<(), String>,
) -> Result<Instance, String> {
    target.validate_icon(root)?;
    let (bytes, actual) = snapshot(path, cancel).map_err(|e| e.to_string())?;
    if digest != actual {
        return Err("The modpack changed. Review it again before importing.".into());
    }
    let (plan, files) = plan(&bytes, cancel).map_err(|e| e.to_string())?;
    let selected: HashSet<_> = selected.into_iter().collect();
    match files {
        Files::Modrinth(mut files) => {
            files.retain(|f| !f.optional() || selected.contains(&f.path));
            plan.publish(
                root,
                target,
                (files, &payload::client("Modrinth", allowed, cancel)),
                cancel,
                progress,
                prepare,
            )
        }
        Files::CurseForge { mut files, .. } => {
            files.retain(|f| f.required || selected.contains(&f.label()));
            let downloads = curseforge::resolve(&files, cancel)?;
            plan.publish(
                root,
                target,
                (
                    downloads,
                    &payload::client("CurseForge", curseforge::allowed, cancel),
                ),
                cancel,
                progress,
                prepare,
            )
        }
    }
    .map_err(|e| e.to_string())
}

pub(crate) fn check(cancel: &AtomicBool) -> io::Result<()> {
    if cancel.load(Ordering::Relaxed) {
        return Err(io::Error::new(
            io::ErrorKind::Interrupted,
            crate::operation::fail("cancelled", "Import cancelled"),
        ));
    }
    Ok(())
}

// Read through EOF (including the ZIP CRC check), never trusting a declared size alone.
pub(crate) fn transfer(
    mut input: impl Read,
    mut remaining: u64,
    cancel: &AtomicBool,
    mut consume: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    let mut buffer = [0; 64 * 1024];
    let expected = remaining;
    loop {
        check(cancel)?;
        let count = input.read(&mut buffer).map_err(|err| {
            if err.kind() == io::ErrorKind::TimedOut
                || matches!(
                    err.get_ref().and_then(|e| e.downcast_ref::<ureq::Error>()),
                    Some(ureq::Error::Timeout(_))
                )
            {
                io::Error::new(io::ErrorKind::TimedOut, "Modpack file read timed out")
            } else {
                err
            }
        })?;
        if count == 0 && remaining == 0 {
            return Ok(());
        }
        if count == 0 || count as u64 > remaining {
            return Err(io::Error::new(
                if count == 0 {
                    io::ErrorKind::UnexpectedEof
                } else {
                    io::ErrorKind::InvalidData
                },
                format!(
                    "length mismatch: expected {expected} bytes, received {}{}",
                    if count == 0 { "" } else { "at least " },
                    expected - remaining + count as u64
                ),
            ));
        }
        remaining -= count as u64;
        consume(&buffer[..count])?;
    }
}

// Hash and extract the same immutable bytes, even if the source is replaced mid-import.
fn snapshot(path: &Path, cancel: &AtomicBool) -> io::Result<(Vec<u8>, String)> {
    check(cancel)?;
    let meta = path.symlink_metadata()?;
    if !meta.is_file() || meta.len() > MAX_ARCHIVE {
        return Err(io::Error::other("Invalid or oversized modpack archive"));
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    let mut hash = Sha256::new();
    transfer(File::open(path)?, meta.len(), cancel, |chunk| {
        hash.update(chunk);
        bytes.extend_from_slice(chunk);
        Ok(())
    })?;
    Ok((bytes, format!("{:x}", hash.finalize())))
}

// zip indexes entries by name, so its length alone cannot detect duplicate members.
// Require a complete, single-disk, non-ZIP64 directory before allocating the index.
fn entry_count(bytes: &[u8]) -> io::Result<usize> {
    let tail = &bytes[bytes.len().saturating_sub(22 + 65535)..];
    for (offset, end) in tail.windows(22).enumerate().rev() {
        if !end.starts_with(b"PK\x05\x06") {
            continue;
        }
        let word = |i: usize| u16::from_le_bytes([end[i], end[i + 1]]) as usize;
        let dword = |i: usize| u32::from_le_bytes(end[i..i + 4].try_into().unwrap()) as u64;
        if offset + 22 + word(20) != tail.len() {
            continue;
        }
        let count = word(10);
        if dword(4) == 0
            && word(8) == count
            && (1..=20_000).contains(&count)
            && dword(16) + dword(12) == (bytes.len() - tail.len() + offset) as u64
        {
            return Ok(count);
        }
        break;
    }
    Err(io::Error::other("Invalid or oversized ZIP directory"))
}

pub(crate) fn check_curseforge(bytes: &[u8]) -> io::Result<()> {
    if !matches!(
        plan(bytes, &AtomicBool::new(false))?.1,
        Files::CurseForge { .. }
    ) {
        return Err(io::Error::other("Expected a CurseForge manifest ZIP"));
    }
    Ok(())
}

fn plan<'a>(bytes: &'a [u8], cancel: &AtomicBool) -> io::Result<(Plan<'a>, Files)> {
    let count = entry_count(bytes)?;
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    if archive.len() != count {
        return Err(io::Error::other("Duplicate ZIP entries"));
    }
    let mut members = Names::default();
    let mut entries = Vec::new();
    let mut index = None;
    let mut total = 0;
    for i in 0..count {
        check(cancel)?;
        let entry = archive.by_index(i)?;
        let size = entry.size();
        if size > 256 * MIB || total + size > 1024 * MIB {
            return Err(io::Error::other(
                "Modpack archive expands beyond the size limit",
            ));
        }
        total += size;
        let directory = entry.is_dir();
        let kind = entry.unix_mode().unwrap_or(0) & 0o170000;
        let expected = if directory { 0o040000 } else { 0o100000 };
        if (directory && size != 0) || (kind != 0 && kind != expected) {
            return Err(io::Error::other("Invalid ZIP entry type"));
        }
        // Use only UTF-8 names shared by the local header and central directory.
        let local = bytes
            .get(entry.header_start() as usize..)
            .unwrap_or_default();
        if local.len() < 30 || !local.starts_with(b"PK\x03\x04") {
            return Err(io::Error::other("Invalid ZIP header"));
        }
        let length = u16::from_le_bytes([local[26], local[27]]) as usize;
        let raw = local.get(30..30 + length).unwrap_or_default();
        if raw != entry.name_raw() || length > 1042 {
            return Err(io::Error::other("Invalid ZIP entry name"));
        }
        let name = std::str::from_utf8(raw).map_err(io::Error::other)?;
        let path = name.strip_suffix('/').unwrap_or(name);
        validate_path(path, 33)?;
        members.register(path, directory)?;
        if matches!(name, INDEX | manifest::INDEX) {
            if size > 4 * MIB || index.is_some() {
                return Err(io::Error::other("Invalid modpack index size or count"));
            }
            let mut data = Vec::with_capacity(size as usize);
            transfer(entry, size, cancel, |chunk| {
                data.extend_from_slice(chunk);
                Ok(())
            })?;
            index = Some((name, data));
        } else if let Some((layer, target)) = path.split_once('/') {
            entries.push((layer, target, directory, i));
        }
    }
    drop(members);
    let (mut name, version, loader, mut files) = match index {
        Some((INDEX, data)) => {
            let index: Index = serde_json::from_slice(&data)?;
            if index.format_version != 1
                || index.game != "minecraft"
                || index.version_id.is_empty()
                || index.version_id.chars().nth(256).is_some()
            {
                return Err(io::Error::other("Invalid Modrinth modpack index"));
            }
            let (version, loader) = index.dependencies.resolve()?;
            (index.name, version, loader, Files::Modrinth(index.files))
        }
        Some((manifest::INDEX, data)) => manifest::parse(&data)?,
        _ => {
            return Err(io::Error::other(
                "Missing modrinth.index.json or CurseForge manifest.json",
            ));
        }
    };
    let count = match &files {
        Files::Modrinth(files) => files.len(),
        Files::CurseForge { files, .. } => files.len(),
    };
    if count > 10_000 || name.trim().is_empty() || name.chars().nth(256).is_some() {
        return Err(io::Error::other("Invalid modpack name or file count"));
    }
    let mut targets = Names::default();
    let mut overrides = BTreeMap::new();
    for (layer, target, directory, i) in entries {
        let client = match &files {
            Files::Modrinth(_) if layer == "overrides" => false,
            Files::Modrinth(_) if layer == "client-overrides" => true,
            Files::CurseForge { overrides, .. } if overrides == layer => false,
            _ => continue,
        };
        targets.register(target, directory)?;
        if !directory {
            if client {
                overrides.insert(target, i);
            } else {
                overrides.entry(target).or_insert(i);
            }
        }
    }
    for path in overrides.keys() {
        validate_target(path, &loader)?;
    }
    let unresolved = if let Files::Modrinth(files) = &mut files {
        files.retain(|file| {
            !file
                .env
                .as_ref()
                .is_some_and(|env| env.client == Side::Unsupported)
        });
        for file in files.iter() {
            check(cancel)?;
            file.validate()?;
        }
        validate_downloads(files, targets, &loader, &overrides, true)?;
        files.retain(|file| !overrides.contains_key(file.path.as_str()));
        None
    } else {
        Some(targets)
    };
    name.truncate(name.trim_end().len());
    name.drain(..name.len() - name.trim_start().len());
    Ok((
        Plan {
            archive,
            name,
            version,
            loader,
            overrides,
            unresolved,
        },
        files,
    ))
}

fn validate_downloads<'a>(
    files: &'a [impl Payload],
    mut targets: Names<'a>,
    loader: &Loader,
    overrides: &BTreeMap<&str, usize>,
    allow_override: bool,
) -> io::Result<()> {
    let mut seen = HashSet::new();
    let mut bytes = 0;
    for file in files {
        let path = file.path();
        validate_target(path, loader)?;
        if !seen.insert(path) {
            return Err(io::Error::other("Duplicate modpack download"));
        }
        if overrides.contains_key(path) {
            if allow_override {
                continue;
            }
            return Err(io::Error::other(format!(
                "Override conflicts with CurseForge download: {path}"
            )));
        }
        targets.register(path, false)?;
        bytes += file.size();
        if bytes > 8192 * MIB {
            return Err(io::Error::other("Modpack downloads exceed the size limit"));
        }
    }
    Ok(())
}

// Include implicit directories: config/A and Config/B alias on insensitive volumes.
#[derive(Default)]
struct Names<'a>(HashMap<String, (&'a str, bool)>);

impl<'a> Names<'a> {
    fn register(&mut self, mut path: &'a str, mut directory: bool) -> io::Result<()> {
        loop {
            let key = path.to_lowercase();
            if let Some(previous) = self.0.get(&key) {
                if *previous != (path, directory) {
                    return Err(io::Error::other("Conflicting modpack paths"));
                }
                return Ok(());
            }
            if self.0.len() >= 40_000 {
                return Err(io::Error::other("Too many modpack paths"));
            }
            self.0.insert(key, (path, directory));
            let Some((parent, _)) = path.rsplit_once('/') else {
                return Ok(());
            };
            path = parent;
            directory = true;
        }
    }
}

pub(crate) fn validate_path(path: &str, depth: usize) -> io::Result<()> {
    for (i, part) in path.split('/').enumerate() {
        let stem = part.split('.').next().unwrap().trim_end();
        if i >= depth
            || part.is_empty()
            || part.len() > 255
            || part.ends_with(['.', ' '])
            || part.contains(['\\', ':', '<', '>', '"', '|', '?', '*'])
            || part.chars().any(char::is_control)
            || ["con", "prn", "aux", "nul", "conin$", "conout$"]
                .iter()
                .any(|s| stem.eq_ignore_ascii_case(s))
            || (stem
                .get(..3)
                .is_some_and(|s| s.eq_ignore_ascii_case("com") || s.eq_ignore_ascii_case("lpt"))
                && matches!(
                    &stem[3..],
                    "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                ))
        {
            return Err(io::Error::other("Unsafe modpack path"));
        }
    }
    Ok(())
}

fn validate_target(path: &str, loader: &Loader) -> io::Result<()> {
    let (first, rest) = path.split_once('/').unwrap_or((path, ""));
    if path.len() > 1024 || first.starts_with('.') || first.eq_ignore_ascii_case("tmp") {
        return Err(io::Error::other("Reserved modpack path"));
    }
    if first.eq_ignore_ascii_case("mods")
        && (matches!(loader, Loader::Vanilla)
            || first != "mods"
            || rest.contains('/')
            || rest.starts_with('.')
            || !(rest.ends_with(".jar") || rest.ends_with(".jar.disabled")))
    {
        return Err(io::Error::other(
            "Expected a mod loader and a mod JAR in mods/",
        ));
    }
    Ok(())
}

pub(crate) fn hex(s: &str, len: usize) -> bool {
    s.len() == len && s.bytes().all(|b| b.is_ascii_hexdigit())
}

pub(crate) type Request<'a> = dyn Fn(&str) -> Result<Body, String> + 'a;

pub(crate) fn agent() -> Agent {
    crate::network::pooled(crate::network::Client::Content)
}

pub(crate) fn request_error(provider: &str, error: ureq::Error) -> String {
    use ureq::{Error, Timeout};
    if let Err(cancelled) = crate::operation::checkpoint() {
        return cancelled;
    }
    if crate::download::offline() {
        return crate::operation::fail("offline", "Downloads are offline");
    }
    let category = match &error {
        Error::Timeout(_) => "timeout",
        Error::HostNotFound => "dns",
        Error::Tls(_) | Error::Rustls(_) => "tls",
        Error::StatusCode(_) => "http",
        _ => "network",
    };
    crate::operation::fail(
        category,
        match error {
            Error::StatusCode(code) => format!("{provider} request failed (HTTP {code})"),
            Error::HostNotFound => format!("Could not resolve {provider} host"),
            Error::Timeout(Timeout::Resolve) => format!("{provider} DNS lookup timed out"),
            Error::Timeout(Timeout::Connect) => format!("{provider} connection timed out"),
            Error::Timeout(Timeout::PerRead | Timeout::RecvResponse) => {
                format!("{provider} response timed out")
            }
            Error::Timeout(_) => format!("{provider} request timed out"),
            Error::Tls(_) | Error::Rustls(_) => format!("{provider} TLS connection failed"),
            Error::Io(err) => format!("{provider} network error: {}", err.kind()),
            _ => format!("Could not reach {provider}"),
        },
    )
}

pub(crate) fn client(provider: &'static str) -> impl Fn(&str) -> Result<Body, String> {
    let agent = agent();
    move |url| {
        let response =
            crate::network::content_get(&agent, url).map_err(|e| request_error(provider, e))?;
        if response.status() != 200 {
            return Err(format!(
                "{provider} request failed (HTTP {})",
                response.status()
            ));
        }
        Ok(response.into_body())
    }
}

impl Download {
    fn optional(&self) -> bool {
        self.env
            .as_ref()
            .is_some_and(|env| env.client == Side::Optional)
    }

    fn validate(&self) -> io::Result<()> {
        validate_path(&self.path, 32)?;
        if self.file_size > 1024 * MIB
            || !hex(&self.hashes.sha1, 40)
            || !hex(&self.hashes.sha512, 128)
            || !(1..=16).contains(&self.downloads.len())
            || !self.downloads.iter().all(|url| allowed(url))
        {
            return Err(io::Error::other("Invalid or untrusted modpack download"));
        }
        Ok(())
    }
}

impl Payload for Download {
    fn path(&self) -> &str {
        &self.path
    }
    fn size(&self) -> u64 {
        self.file_size
    }
    fn key(&self) -> String {
        self.hashes.sha512.to_ascii_lowercase()
    }
    fn urls(&self) -> &[String] {
        &self.downloads
    }

    fn verify(
        &self,
        input: impl Read,
        mut output: impl Write,
        cancel: &AtomicBool,
    ) -> io::Result<()> {
        let mut sha1 = Sha1::new();
        let mut sha512 = Sha512::new();
        transfer(input, self.file_size, cancel, |chunk| {
            sha1.update(chunk);
            sha512.update(chunk);
            output.write_all(chunk)
        })?;
        if !self
            .hashes
            .sha512
            .eq_ignore_ascii_case(&format!("{:x}", sha512.finalize()))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "SHA-512 checksum mismatch",
            ));
        }
        if !self
            .hashes
            .sha1
            .eq_ignore_ascii_case(&format!("{:x}", sha1.finalize()))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "SHA-1 checksum mismatch",
            ));
        }
        Ok(())
    }
}

pub(crate) fn allowed(url: &str) -> bool {
    let Some((authority, _)) = url.strip_prefix("https://").and_then(|s| s.split_once('/')) else {
        return false;
    };
    authority
        .strip_suffix(":443")
        .unwrap_or(authority)
        .eq_ignore_ascii_case("cdn.modrinth.com")
        && !url.contains(['\\', '#'])
        && url.bytes().all(|b| b.is_ascii_graphic())
        && url::Url::parse(url).is_ok()
}

pub(crate) fn directory(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)?;
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    let linked = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    if !meta.is_dir() || linked {
        return Err(io::Error::other("Unsafe modpack directory"));
    }
    Ok(())
}

fn file_error(path: &str, error: io::Error) -> io::Error {
    if error.kind() == io::ErrorKind::Interrupted {
        return error;
    }
    io::Error::new(error.kind(), format!("{path}: {error}"))
}

fn output(root: &Path, path: &str) -> io::Result<File> {
    let mut target = root.to_path_buf();
    for part in path.split('/') {
        directory(&target)?;
        target.push(part);
    }
    File::create_new(target)
}

impl Plan<'_> {
    fn publish(
        mut self,
        root: &Path,
        target: Creation,
        (files, request): (Vec<impl Payload>, &payload::Get<'_>),
        cancel: &AtomicBool,
        progress: &dyn Fn(Progress<'_>),
        prepare: impl FnOnce(&Path, &str, &Loader) -> Result<(), String>,
    ) -> io::Result<Instance> {
        check(cancel)?;
        if let Some(targets) = self.unresolved {
            validate_downloads(&files, targets, &self.loader, &self.overrides, false)?;
        }
        let instances = root.join("instances");
        directory(root)?;
        let games = crate::runtime::games_root(root).map_err(io::Error::other)?;
        directory(&instances)?;
        directory(&games)?;
        let staging = tempfile::tempdir_in(&instances)?;
        let instance = target
            .create(
                staging.path(),
                self.version,
                self.loader,
                crate::preferences::load(root)
                    .map_err(io::Error::other)?
                    .memory_mb,
            )
            .map_err(io::Error::other)?;
        let cache = root.join("runtime");
        directory(&cache)?;
        check(cancel)?;
        prepare(&cache, &instance.version, &instance.loader).map_err(io::Error::other)?;
        check(cancel)?;
        let filename = format!("{}.json", instance.id);
        let record = TempPath::try_from_path(staging.path().join(&filename))?;
        // The UUID is already unique. Keep the exact directory under a rollback guard
        // until the record is visible, without replacing an existing game on collision.
        let game = Builder::new()
            .prefix(&instance.id)
            .rand_bytes(0)
            .tempdir_in(&games)?;
        let total = files.len() + self.overrides.len();
        let mut meter = payload::Meter::new(total, progress);
        for file in files {
            check(cancel)?;
            crate::operation::stage("transfer", Some(file.path()));
            payload::install(&file, request, &cache, game.path(), cancel, &mut meter)
                .map_err(|e| file_error(file.path(), e))?;
            meter.complete(file.path(), file.size());
        }
        for (path, i) in self.overrides {
            crate::operation::stage("extract", Some(path));
            check(cancel)?;
            let entry = self
                .archive
                .by_index(i)
                .map_err(|e| io::Error::other(format!("{path}: extract: {e}")))?;
            let size = entry.size();
            let mut file = output(game.path(), path)
                .map_err(|e| io::Error::other(format!("{path}: create: {}", e.kind())))?;
            meter.start(path, size);
            transfer(entry, size, cancel, |chunk| {
                file.write_all(chunk)?;
                meter.advance(path, size, chunk.len());
                Ok(())
            })
            .map_err(|e| file_error(path, e))?;
            meter.complete(path, size);
        }
        check(cancel)?;
        crate::operation::commit().map_err(io::Error::other)?;
        record
            .persist_noclobber(instances.join(filename))
            .map_err(|e| e.error)?;
        let _ = game.keep();
        Ok(instance)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn distinguish_connection_response_and_stalled_payload() {
        use ureq::{Error, Timeout};
        for (stage, expected) in [
            (Timeout::Connect, "connection"),
            (Timeout::PerRead, "response"),
        ] {
            let message = request_error("Modrinth", Error::Timeout(stage));
            assert!(message.contains(expected) && message.contains("timed out"));
        }
        struct Stalled;
        impl Read for Stalled {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(Error::Timeout(Timeout::PerRead).into_io())
            }
        }
        let input = &b"partial"[..];
        let mut bytes = Vec::new();
        let err = transfer(
            input.chain(Stalled),
            100,
            &AtomicBool::new(false),
            |chunk| {
                bytes.extend_from_slice(chunk);
                Ok(())
            },
        )
        .unwrap_err();
        assert_eq!(bytes, b"partial");
        assert_eq!(err.kind(), io::ErrorKind::TimedOut);
        assert_eq!(err.to_string(), "Modpack file read timed out");
    }

    fn index(files: Vec<Value>) -> Value {
        json!({
            "formatVersion": 1, "game": "minecraft", "versionId": "2.0", "name": " Mountain ",
            "dependencies": {"minecraft": "1.21.11", "fabric-loader": "0.20.1"}, "files": files
        })
    }

    fn download(path: &str, client: &str) -> Value {
        json!({
            "path": path, "fileSize": 3, "downloads": ["https://cdn.modrinth.com/item"],
            "env": {"client": client, "server": "required"},
            "hashes": {"sha1": format!("{:x}", Sha1::digest(b"abc")),
                       "sha512": format!("{:x}", Sha512::digest(b"abc"))}
        })
    }

    fn pack(path: &Path, index: Value, entries: &[(&str, &str)]) {
        let mut zip = ZipWriter::new(File::create(path).unwrap());
        let options = SimpleFileOptions::default();
        zip.start_file(INDEX, options).unwrap();
        serde_json::to_writer(&mut zip, &index).unwrap();
        for &(name, data) in entries {
            zip.start_file(name, options).unwrap();
            zip.write_all(data.as_bytes()).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn client_overrides_win_in_either_order_and_publish_last() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("different.mrpack");
        let mut entries = [
            ("client-overrides/config/options", "client"),
            ("overrides/config/options", "common"),
            ("overrides/mods/item.jar", "item"),
            ("server-overrides/server.txt", "server"),
        ];
        for i in 0..2 {
            let root = dir.path().join(i.to_string());
            crate::preferences::save(
                &root,
                crate::preferences::Preferences {
                    memory_mb: 4096,
                    ..Default::default()
                },
            )
            .unwrap();
            pack(
                &path,
                index(vec![
                    download("config/options", "required"),
                    download("mods/optional.jar", "optional"),
                    download("mods/server.jar", "unsupported"),
                ]),
                &entries,
            );
            let review = inspect(&path).unwrap();
            assert_eq!(review.name, "Mountain");
            assert_eq!(review.version, "1.21.11");
            assert_eq!(review.loader, Loader::Fabric("0.20.1".into()));
            assert!(review.required.is_empty());
            assert_eq!(review.optional, ["mods/optional.jar"]);
            assert_eq!(review.overrides, ["config/options", "mods/item.jar"]);
            assert_eq!(
                review.digest,
                format!("{:x}", Sha256::digest(fs::read(&path).unwrap()))
            );
            let instances = root.join("instances");
            let installed = install_with(
                &root,
                (&path, &review.digest),
                Creation::new(
                    "Custom".into(),
                    Some("book".into()),
                    Some("  合作  ".into()),
                )
                .unwrap(),
                vec![],
                &AtomicBool::new(false),
                &|_| {
                    assert!(library::list(&instances).unwrap().is_empty());
                    fs::write(&path, b"changed").unwrap();
                },
                |cache, game, loader| {
                    assert_eq!(cache, root.join("runtime"));
                    assert_eq!(game, review.version);
                    assert_eq!(loader, &review.loader);
                    Ok(())
                },
            )
            .unwrap();
            let game = root.join("games").join(&installed.id);
            assert_eq!(installed.name, "Custom");
            assert_eq!(installed.memory_mb, 4096);
            assert_eq!(installed.icon.as_deref(), Some("book"));
            assert_eq!(installed.group, "合作");
            assert_eq!(library::list(&instances).unwrap(), [installed]);
            assert_eq!(fs::read(game.join("config/options")).unwrap(), b"client");
            assert_eq!(fs::read(game.join("mods/item.jar")).unwrap(), b"item");
            assert!(!game.join("mods/optional.jar").exists());
            assert!(!game.join("server.txt").exists());
            entries.reverse();
        }
    }

    #[test]
    fn custom_icon_survives_staged_pack_publication() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let mut png = Vec::new();
        let encoder = png::Encoder::new(&mut png, 1, 1);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[1]).unwrap();
        writer.finish().unwrap();
        let icon = library::store_instance_icon(root, &png).unwrap();
        let path = root.join("new.mrpack");
        let mut manifest = index(vec![]);
        manifest["dependencies"] = json!({"minecraft":"26.3"});
        pack(&path, manifest, &[]);
        let review = inspect(&path).unwrap();
        let installed = crate::download::cache_only(true, || {
            install_with_layout(
                root,
                &path,
                &review.digest,
                review.name,
                vec![],
                &AtomicBool::new(false),
                &|_| {},
                Some(icon.clone()),
                Some("  Mixed Case  ".into()),
            )
        })
        .unwrap();
        assert_eq!(installed.group, "Mixed Case");
        assert_eq!(installed.icon.as_ref(), Some(&icon));
        assert_eq!(library::instance_icon_bytes(root, &icon).unwrap(), png);
    }

    #[test]
    fn invalid_layout_rejects_install_before_staging() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("data");
        let path = dir.path().join("pack.mrpack");
        pack(&path, index(vec![]), &[]);
        let review = inspect(&path).unwrap();
        for (icon, group) in [("unknown", "Group"), ("star", "a\nb")] {
            let result = install_with_layout(
                &root,
                &path,
                &review.digest,
                "New".into(),
                vec![],
                &AtomicBool::new(false),
                &|_| panic!("extraction started"),
                Some(icon.into()),
                Some(group.into()),
            );
            assert!(result.is_err());
            assert!(!root.exists());
        }
    }

    #[test]
    fn changed_archive_and_late_cancellation_leave_no_instance_or_game() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pack.mrpack");
        let root = dir.path().join("data");
        pack(&path, index(vec![]), &[]);
        let old = inspect(&path).unwrap();
        pack(&path, index(vec![]), &[("overrides/config/options", "new")]);
        let cancel = AtomicBool::new(false);
        let run = |digest: &str| {
            install_with(
                &root,
                (&path, digest),
                Creation::new("New".into(), Some("star".into()), Some("Group".into())).unwrap(),
                vec![],
                &cancel,
                &|event| cancel.store(event.done == 1, Ordering::Relaxed),
                |_, _, _| Ok(()),
            )
        };
        assert!(run(&old.digest).is_err());
        assert!(!root.exists());
        assert!(run(&inspect(&path).unwrap().digest).is_err());
        assert!(cancel.load(Ordering::Relaxed));
        for folder in ["instances", "games"] {
            assert!(fs::read_dir(root.join(folder)).unwrap().next().is_none());
        }
    }

    #[test]
    fn rejects_unsafe_archive_members_and_conflicting_targets() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pack.mrpack");
        for name in [
            "server-overrides/../escape",
            "overrides/a\\b",
            "overrides/C:/x",
            "overrides/.hidden/x",
            "overrides/mods/bad.txt",
            "overrides/config/NUL.txt",
            "overrides/config/other",
            "overrides/Config",
            "client-overrides/Config/OTHER",
        ] {
            pack(
                &path,
                index(vec![]),
                &[("overrides/Config/other", "one"), (name, "two")],
            );
            assert!(inspect(&path).is_err(), "{name}");
        }
        let mut zip = ZipWriter::new(File::create(&path).unwrap());
        zip.start_file(INDEX, SimpleFileOptions::default()).unwrap();
        serde_json::to_writer(&mut zip, &index(vec![])).unwrap();
        zip.add_symlink(
            "server-overrides/link",
            "../outside",
            SimpleFileOptions::default(),
        )
        .unwrap();
        zip.finish().unwrap();
        assert!(inspect(&path).is_err());
    }

    #[test]
    fn record_collision_preserves_existing_data_and_rolls_back_game() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("pack.mrpack");
        pack(&path, index(vec![]), &[("overrides/options.txt", "data")]);
        let digest = inspect(&path).unwrap().digest;
        let games = root.join("games");
        let instances = root.join("instances");
        let result = install_with(
            root,
            (&path, &digest),
            Creation::new("New".into(), None, None).unwrap(),
            vec![],
            &AtomicBool::new(false),
            &|progress| {
                if progress.done == progress.total {
                    let game = fs::read_dir(&games)
                        .unwrap()
                        .next()
                        .unwrap()
                        .unwrap()
                        .path();
                    let mut record = instances.join(game.file_name().unwrap());
                    record.set_extension("json");
                    fs::write(record, b"existing").unwrap();
                }
            },
            |_, _, _| Ok(()),
        );
        assert!(result.is_err());
        assert!(fs::read_dir(games).unwrap().next().is_none());
        let record = fs::read_dir(instances).unwrap().next().unwrap().unwrap();
        assert_eq!(fs::read(record.path()).unwrap(), b"existing");
    }

    #[test]
    fn reviews_only_safe_client_downloads_and_rejects_aliases_with_overrides() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pack.mrpack");
        let mut file = download("config/item", "required");
        file.as_object_mut().unwrap().remove("env");
        pack(&path, index(vec![file]), &[]);
        assert_eq!(inspect(&path).unwrap().required, ["config/item"]);
        for target in [
            "../bad",
            "/file",
            "a//b",
            "mods/wrong.txt",
            "config",
            "Config/item",
        ] {
            pack(
                &path,
                index(vec![download(target, "required")]),
                &[("overrides/config/item", "data")],
            );
            assert!(inspect(&path).is_err(), "{target}");
        }
    }

    #[test]
    fn rejects_unsupported_dependencies_untrusted_urls_and_oversized_downloads() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pack.mrpack");
        for url in [
            "http://cdn.modrinth.com/x",
            "https://cdn.modrinth.com.evil.test/x",
            "https://cdn.modrinth.com@evil.test/x",
            "https://cdn.modrinth.com:444/x",
            "https://github.com/x",
            "https://cdn.modrinth.com/x#fragment",
        ] {
            let mut file = download("mods/item.jar", "optional");
            file["downloads"][0] = json!(url);
            pack(&path, index(vec![file]), &[]);
            assert!(inspect(&path).is_err(), "{url}");
        }
        let mut file = download("mods/item.jar", "required");
        file["fileSize"] = json!(1024 * MIB + 1);
        pack(&path, index(vec![file]), &[]);
        assert!(inspect(&path).is_err());
        for dependencies in [
            json!({"minecraft":"../1.21.1"}),
            json!({"minecraft":"1.21.11", "fabric-loader":"../0.19.0"}),
            json!({"minecraft":"1.21.11", "quilt-loader":""}),
            json!({"minecraft":"1.21.11", "quilt-loader":null}),
            json!({"minecraft":"1.21.11", "fabric-loader":"0.19.0", "quilt-loader":"0.29.2"}),
            json!({"minecraft":"1.21.11", "unknown-loader":"1.0.0"}),
            json!({"minecraft":"1.20.1", "forge":"47.4.32", "fabric-loader":"0.19.0"}),
            json!({"minecraft":"1.20.1", "forge":"47.4.999"}),
            json!({"minecraft":"1.21.11", "forge":"47.4.32"}),
            json!({"minecraft":"1.21.11", "neoforge":"26.3.0.119"}),
            json!({"minecraft":"26.3", "neoforge":"26.3.0.119", "quilt-loader":"0.30.1"}),
        ] {
            let mut manifest = index(vec![]);
            manifest["dependencies"] = dependencies;
            pack(&path, manifest, &[]);
            assert!(inspect(&path).is_err());
        }
    }

    #[test]
    fn exported_modrinth_neoforge_profile_keeps_the_pinned_loader() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("export.mrpack");
        let mut manifest = index(vec![]);
        manifest["dependencies"] = json!({"minecraft":"26.3", "neoforge":crate::neo::VERSION});
        pack(&path, manifest, &[("overrides/mods/example.jar", "item")]);
        let review = inspect(&path).unwrap();
        let instance = crate::download::cache_only(true, || {
            install(
                root,
                &path,
                &review.digest,
                review.name,
                vec![],
                &AtomicBool::new(false),
                &|_, _| {},
            )
        })
        .unwrap();
        assert_eq!(
            instance.loader,
            Loader::NeoForge(crate::neo::VERSION.into())
        );
    }

    #[test]
    fn pinned_forge_pack_can_be_reviewed_and_restored_without_a_catalog() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("forge.mrpack");
        let mut manifest = index(vec![]);
        manifest["dependencies"] = json!({"minecraft":"1.20.1", "forge":"47.2.0"});
        pack(&path, manifest, &[("overrides/mods/example.jar", "item")]);
        let review = inspect(&path).unwrap();
        let loader = Loader::Forge("1.20.1-47.2.0".into());
        assert_eq!(review.loader, loader);
        crate::download::cache_only(true, || {
            let row = install(
                root,
                &path,
                &review.digest,
                review.name,
                vec![],
                &AtomicBool::new(false),
                &|_, _| {},
            )
            .unwrap();
            library::change_version(root, &row.id, "1.20.1".into(), Loader::Vanilla).unwrap();
            assert_eq!(library::undo_version(root, &row.id).unwrap().loader, loader);
        });
    }

    #[test]
    fn prepares_and_publishes_the_exact_game_and_loader() {
        for (dependencies, expected) in [
            (json!({"minecraft":"1.21.1"}), Loader::Vanilla),
            (
                json!({"minecraft":"1.21.1", "fabric-loader":"0.19.0"}),
                Loader::Fabric("0.19.0".into()),
            ),
            (
                json!({"minecraft":"1.21.1", "quilt-loader":"0.29.2"}),
                Loader::Quilt("0.29.2".into()),
            ),
        ] {
            let dir = tempfile::tempdir().unwrap();
            let root = dir.path();
            let path = root.join("pack.mrpack");
            let mut manifest = index(vec![]);
            manifest["dependencies"] = dependencies;
            let entries = [("overrides/mods/example.jar", "item")];
            pack(&path, manifest.clone(), &entries);
            if expected == Loader::Vanilla {
                assert!(inspect(&path).is_err());
                pack(&path, manifest, &[]);
            }
            let review = inspect(&path).unwrap();
            assert_eq!(review.loader, expected);
            let mut prepared = false;
            let instance = install_with(
                root,
                (&path, &review.digest),
                Creation::new(review.name, None, None).unwrap(),
                vec![],
                &AtomicBool::new(false),
                &|_| {},
                |cache, game, loader| {
                    assert_eq!(cache, root.join("runtime"));
                    assert_eq!(game, "1.21.1");
                    assert_eq!(loader, &expected);
                    prepared = true;
                    Ok(())
                },
            )
            .unwrap();
            assert!(prepared);
            assert_eq!(instance.icon, None);
            assert!(instance.group.is_empty());
            assert_eq!(instance.version, "1.21.1");
            assert_eq!(instance.loader, expected);
            assert_eq!(library::list(&root.join("instances")).unwrap(), [instance]);
        }
    }

    #[test]
    fn failed_preparation_does_not_publish() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let path = root.join("pack.mrpack");
        pack(&path, index(vec![]), &[]);
        let review = inspect(&path).unwrap();
        let error = install_with(
            root,
            (&path, &review.digest),
            Creation::new(review.name, Some("stone".into()), Some("Group".into())).unwrap(),
            vec![],
            &AtomicBool::new(false),
            &|_| panic!("extraction started"),
            |_, _, _| Err("runtime unavailable".into()),
        )
        .unwrap_err();
        assert_eq!(error, "runtime unavailable");
        for folder in ["instances", "games"] {
            assert!(fs::read_dir(root.join(folder)).unwrap().next().is_none());
        }
    }

    #[test]
    fn failed_install_reuses_only_verified_files_and_reports_progress() {
        use std::cell::{Cell, RefCell};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let path = root.join("recovery.mrpack");
        let mut second = download("mods/b.jar", "required");
        second["downloads"] = json!(["https://cdn.modrinth.com/b?private"]);
        second["hashes"] = json!({"sha1":format!("{:x}",Sha1::digest(b"def")),"sha512":format!("{:x}",Sha512::digest(b"def"))});
        pack(
            &path,
            index(vec![download("mods/a.jar", "required"), second]),
            &[],
        );
        let bytes = fs::read(path).unwrap();
        let cancel = AtomicBool::new(false);
        let calls = Cell::new(0);
        let events = RefCell::new(Vec::new());
        let run = |get: &payload::Get<'_>| {
            let (plan, Files::Modrinth(files)) = plan(&bytes, &cancel).unwrap() else {
                unreachable!()
            };
            plan.publish(
                root,
                Creation::new("Demo".into(), None, None).unwrap(),
                (files, get),
                &cancel,
                &|p| {
                    events.borrow_mut().push((
                        p.file.map(str::to_owned),
                        p.file_done,
                        p.file_total,
                        p.done,
                    ))
                },
                |_, _, _| Ok(()),
            )
        };
        let error = run(&|url| {
            if url.ends_with("item") {
                return Ok(Body::builder().data(b"abc"));
            }
            calls.set(calls.get() + 1);
            Err(io::Error::other(
                "request: Modrinth request failed (HTTP 404)",
            ))
        })
        .unwrap_err()
        .to_string();
        assert_eq!(calls.get(), 1);
        assert!(
            error.contains("mods/b.jar")
                && error.contains("HTTP 404")
                && !error.contains("private")
        );
        assert!(library::list(&root.join("instances")).unwrap().is_empty());
        assert_eq!(fs::read_dir(root.join("games")).unwrap().count(), 0);
        let row = run(&|url| {
            assert!(!url.ends_with("item"));
            calls.set(calls.get() + 1);
            if calls.get() == 2 {
                return Ok(Body::builder().data(b"x"));
            }
            Ok(Body::builder().data(b"def"))
        })
        .unwrap();
        assert_eq!(calls.get(), 3);
        let game = root.join("games").join(row.id);
        assert_eq!(fs::read(game.join("mods/b.jar")).unwrap(), b"def");
        assert_eq!(
            events.borrow().last().unwrap(),
            &(Some("mods/b.jar".into()), 3, 3, 2)
        );
        fs::write(game.join("mods/a.jar"), b"xyz").unwrap();
        let offline = crate::download::cache_only(true, || run(&|_| panic!("cache miss"))).unwrap();
        assert_eq!(
            fs::read(root.join("games").join(offline.id).join("mods/a.jar")).unwrap(),
            b"abc"
        );
        let corrupt = root
            .join("runtime/pack-files")
            .join(format!("{:x}", Sha512::digest(b"abc")));
        fs::write(&corrupt, b"xyz").unwrap();
        let error = run(&|_| Ok(Body::builder().data(b"bad")))
            .unwrap_err()
            .to_string();
        assert!(error.contains("mods/a.jar") && error.contains("SHA-512"));
        assert_eq!(fs::read(&corrupt).unwrap(), b"xyz");
        let err = run(&|_| {
            cancel.store(true, Ordering::Release);
            Ok(Body::builder().data(b"abc"))
        })
        .unwrap_err();
        assert_eq!(err.to_string(), "Import cancelled");
        assert_eq!(library::list(&root.join("instances")).unwrap().len(), 2);
    }

    #[test]
    fn transient_reads_stop_after_three_attempts_without_leaking_the_request() {
        struct Broken;
        impl Read for Broken {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(io::Error::new(
                    io::ErrorKind::ConnectionReset,
                    "https://cdn.modrinth.com/item?secret",
                ))
            }
        }
        let tmp = tempfile::tempdir().unwrap();
        let calls = std::cell::Cell::new(0);
        let file: Download = serde_json::from_value(download("mods/Item.jar", "required")).unwrap();
        let error = payload::install(
            &file,
            &|_| {
                calls.set(calls.get() + 1);
                Ok(Body::builder().reader(Broken))
            },
            tmp.path(),
            tmp.path(),
            &AtomicBool::new(false),
            &mut payload::Meter::new(1, &|_| {}),
        )
        .unwrap_err()
        .to_string();
        assert_eq!(calls.get(), 3);
        assert!(
            error.contains("transfer") && error.contains("attempt 3") && !error.contains("secret")
        );
        assert_eq!(
            fs::read_dir(tmp.path().join("pack-files")).unwrap().count(),
            0
        );
    }

    #[test]
    fn download_requires_exact_length_and_both_digests() {
        let mut file: Download =
            serde_json::from_value(download("mods/a.jar", "required")).unwrap();
        let cancel = AtomicBool::new(false);
        let mut output = Vec::new();
        file.verify(&b"abc"[..], &mut output, &cancel).unwrap();
        assert_eq!(output, b"abc");
        for input in ["ab", "abcd", "abd"] {
            assert!(file.verify(input.as_bytes(), io::sink(), &cancel).is_err());
        }
        file.hashes.sha1 = "0".repeat(40);
        assert!(file.verify(&b"abc"[..], io::sink(), &cancel).is_err());
        file.hashes.sha1 = format!("{:x}", Sha1::digest(b"abc"));
        file.hashes.sha512 = "0".repeat(128);
        assert!(file.verify(&b"abc"[..], io::sink(), &cancel).is_err());
    }
}
