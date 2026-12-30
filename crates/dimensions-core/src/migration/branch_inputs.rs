use super::Contents;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, Metadata},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

const FORMAT: u16 = 1;
const MAX_DEPTH: usize = 64;
const MAX_FILES: usize = 100_000;
const MAX_BYTES: u64 = 256 * 1024 * 1024 * 1024;
const CHANGED: &str = "The source changed. Review the instance again before copying.";

/// A stable, serialized description of the environment inputs used to create a branch.
#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub(crate) struct Manifest {
    format: u16,
    root: Option<Identity>,
    entries: Vec<Entry>,
    bytes: u64,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Entry {
    path: String,
    kind: Kind,
    len: u64,
    sha256: Option<String>,
    source: Identity,
    mod_state: Option<ModState>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Directory,
    File,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum ModState {
    Enabled,
    Disabled,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
struct Identity {
    directory: bool,
    len: u64,
    modified_nanos: u128,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(unix)]
    changed_seconds: i64,
    #[cfg(unix)]
    changed_nanos: i64,
    #[cfg(windows)]
    created_nanos: u128,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ComparisonClass {
    Mod,
    Config,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct ComparisonEntry<'a> {
    pub class: ComparisonClass,
    pub path: &'a str,
    pub sha256: &'a str,
    pub enabled: Option<bool>,
}

impl Identity {
    fn read(path: &Path) -> io::Result<Self> {
        let metadata = path.symlink_metadata()?;
        #[cfg(windows)]
        if metadata.is_file() {
            drop(crate::swap::mod_source(path)?);
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::MetadataExt;
            if metadata.is_file() && metadata.nlink() != 1 {
                // swap validates the sole legitimate two-link undo anchor and rejects every
                // user-created or unrelated hard link.
                return Self::from_metadata(crate::swap::mod_source(path)?.metadata()?);
            }
        }
        Self::from_metadata(metadata)
            .map_err(|error| io::Error::other(format!("{}: {error}", path.display())))
    }

    fn from_metadata(meta: Metadata) -> io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
            return Err(io::Error::other("Unexpected reparse point in instance"));
        }
        if !meta.is_dir() && !meta.is_file() {
            return Err(io::Error::other(
                "Unexpected link or special file in instance",
            ));
        }
        Ok(Self {
            directory: meta.is_dir(),
            // Directory byte length changes when excluded lock files appear on APFS.
            len: if meta.is_dir() { 0 } else { meta.len() },
            // Directory mtimes include excluded runtime/session children. Their inode plus the
            // independently rescanned included tree is the stable physical-source identity.
            modified_nanos: if meta.is_dir() {
                0
            } else {
                nanos(meta.modified()?)?
            },
            #[cfg(unix)]
            device: meta.dev(),
            #[cfg(unix)]
            inode: meta.ino(),
            #[cfg(unix)]
            changed_seconds: if meta.is_dir() { 0 } else { meta.ctime() },
            #[cfg(unix)]
            changed_nanos: if meta.is_dir() { 0 } else { meta.ctime_nsec() },
            #[cfg(windows)]
            created_nanos: nanos(meta.created()?)?,
        })
    }

    fn verify(&self, path: &Path) -> io::Result<()> {
        if *self != Self::read(path)? {
            return Err(io::Error::other(CHANGED));
        }
        Ok(())
    }
}

fn nanos(time: SystemTime) -> io::Result<u128> {
    time.duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .map_err(|_| io::Error::other("Invalid file timestamp"))
}

impl Manifest {
    pub(crate) fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Canonical UI/storage representation. Entry ordering makes this deterministic.
    pub(crate) fn serialized(&self) -> Result<Vec<u8>, String> {
        serde_json::to_vec(self).map_err(|error| error.to_string())
    }

    pub(crate) fn digest(&self) -> Result<String, String> {
        Ok(format!("{:x}", Sha256::digest(self.serialized()?)))
    }

    /// Exact relative-name whitelist for transaction staging. World receipts are checked by W1.
    pub(crate) fn contains(&self, relative: &str) -> bool {
        self.entries
            .binary_search_by(|entry| entry.path.as_str().cmp(relative))
            .is_ok()
    }

    /// Checks immutable content and names, deliberately ignoring publication identities.
    pub(crate) fn matches_copy(&self, copy: &Manifest) -> bool {
        self.format == copy.format
            && self.bytes == copy.bytes
            && self.entries.len() == copy.entries.len()
            && self.entries.iter().zip(&copy.entries).all(|(left, right)| {
                left.path == right.path
                    && left.kind == right.kind
                    && left.len == right.len
                    && left.sha256 == right.sha256
                    && left.mod_state == right.mod_state
            })
    }

    /// A value-only view for branch comparison. It deliberately omits source
    /// identities and every file category that is not a Mod or configuration.
    pub(crate) fn comparison_entries(&self) -> Result<Vec<ComparisonEntry<'_>>, String> {
        if self.format != FORMAT {
            return Err("Unsupported environment manifest version".into());
        }
        if self
            .entries
            .windows(2)
            .any(|pair| pair[0].path >= pair[1].path)
        {
            return Err("Invalid environment manifest".into());
        }
        if self.root.is_none() && (!self.entries.is_empty() || self.bytes != 0) {
            return Err("Invalid environment manifest".into());
        }

        let mut bytes = 0u64;
        let mut result = Vec::new();
        for entry in &self.entries {
            checked_path(Path::new(""), &entry.path)
                .map_err(|_| "Invalid environment manifest".to_string())?;
            match entry.kind {
                Kind::Directory => {
                    if entry.len != 0 || entry.sha256.is_some() || entry.mod_state.is_some() {
                        return Err("Invalid environment manifest".into());
                    }
                    continue;
                }
                Kind::File => {
                    bytes = bytes
                        .checked_add(entry.len)
                        .filter(|bytes| *bytes <= MAX_BYTES)
                        .ok_or_else(|| "Invalid environment manifest".to_string())?;
                }
            }
            let digest = entry
                .sha256
                .as_deref()
                .filter(|digest| {
                    digest.len() == 64 && digest.bytes().all(|byte| byte.is_ascii_hexdigit())
                })
                .ok_or_else(|| "Invalid environment manifest".to_string())?;
            if entry.mod_state != mod_state(&entry.path) {
                return Err("Invalid environment manifest".into());
            }
            if let Some((path, enabled)) = comparison_mod(&entry.path) {
                result.push(ComparisonEntry {
                    class: ComparisonClass::Mod,
                    path,
                    sha256: digest,
                    enabled: Some(enabled),
                });
            } else if comparison_config(&entry.path) {
                result.push(ComparisonEntry {
                    class: ComparisonClass::Config,
                    path: &entry.path,
                    sha256: digest,
                    enabled: None,
                });
            }
        }
        if bytes != self.bytes {
            return Err("Invalid environment manifest".into());
        }
        Ok(result)
    }
}

fn comparison_mod(path: &str) -> Option<(&str, bool)> {
    let (root, _) = path.split_once('/')?;
    if !root.eq_ignore_ascii_case("mods") {
        return None;
    }
    let suffix = |s: &str| {
        path.as_bytes()
            .get(path.len().saturating_sub(s.len())..)
            .is_some_and(|tail| tail.eq_ignore_ascii_case(s.as_bytes()))
    };
    if suffix(".jar.disabled") {
        Some((&path[..path.len() - ".disabled".len()], false))
    } else if suffix(".jar") {
        Some((path, true))
    } else {
        None
    }
}

fn comparison_config(path: &str) -> bool {
    let (root, rest) = path.split_once('/').unwrap_or((path, ""));
    let included =
        matches_ignore_ascii_case(root, &["config", "defaultconfigs", "kubejs", "scripts"])
            || (rest.is_empty()
                && matches_ignore_ascii_case(
                    root,
                    &["options.txt", "optionsof.txt", "optionsshaders.txt"],
                ));
    if !included {
        return false;
    }
    rest.split('/').filter(|part| !part.is_empty()).all(|part| {
        let mut lower = part.to_string();
        lower.make_ascii_lowercase();
        !Contents::Inputs.excluded(&lower)
    })
}

fn matches_ignore_ascii_case(value: &str, candidates: &[&str]) -> bool {
    candidates
        .iter()
        .any(|candidate| value.eq_ignore_ascii_case(candidate))
}

pub(crate) fn scan(game: &Path) -> Result<Manifest, String> {
    crate::operation::checkpoint()?;
    match game.symlink_metadata() {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Manifest {
            format: FORMAT,
            root: None,
            entries: Vec::new(),
            bytes: 0,
        }),
        Err(error) => Err(error.to_string()),
        Ok(meta) => {
            // Root mtime is only a scan-time race detector; it is intentionally not persisted,
            // because excluded runtime.lock/session activity must not invalidate a baseline.
            let root_modified = meta.modified().map_err(|error| error.to_string())?;
            let root = Identity::from_metadata(meta).map_err(|error| error.to_string())?;
            if !root.directory {
                return Err("Game path is not a directory".into());
            }
            let mut manifest = Manifest {
                format: FORMAT,
                root: Some(root),
                entries: Vec::new(),
                bytes: 0,
            };
            visit(game, game, 0, &mut manifest).map_err(|error| error.to_string())?;
            manifest
                .entries
                .sort_unstable_by(|a, b| a.path.cmp(&b.path));
            manifest
                .root
                .as_ref()
                .unwrap()
                .verify(game)
                .map_err(|error| error.to_string())?;
            if game
                .symlink_metadata()
                .and_then(|meta| meta.modified())
                .map_err(|error| error.to_string())?
                != root_modified
            {
                return Err(CHANGED.into());
            }
            for entry in &manifest.entries {
                entry
                    .source
                    .verify(&checked_path(game, &entry.path).map_err(|error| error.to_string())?)
                    .map_err(|error| error.to_string())?;
            }
            Ok(manifest)
        }
    }
}

/// Returns true when this whole directory is opaque world/player data.
fn visit(root: &Path, directory: &Path, depth: usize, out: &mut Manifest) -> io::Result<bool> {
    if depth >= MAX_DEPTH {
        return Err(io::Error::other(
            "Instance directory nesting exceeds 64 levels",
        ));
    }
    let mut children = Vec::new();
    for child in fs::read_dir(directory)? {
        crate::operation::checkpoint().map_err(io::Error::other)?;
        let child = child?;
        let mut lower = child.file_name();
        lower.make_ascii_lowercase();
        let name = lower
            .to_str()
            .ok_or_else(|| io::Error::other("Invalid instance filename"))?;
        let relative_depth = depth + 1;
        if depth == 0 {
            if Contents::Inputs.root(name).is_some() {
                if children.len() >= MAX_FILES {
                    return Err(io::Error::other("Too many environment entries"));
                }
                children.push(child.path());
            }
            continue;
        }
        let mods = depth == 1
            && directory
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("mods"));
        let mod_file = mods
            && (name.ends_with(".jar") || name.ends_with(".jar.disabled"))
            && child.file_type()?.is_file();
        if (!mod_file && Contents::Inputs.excluded(name))
            || (directory
                .file_name()
                .is_some_and(|name| name.eq_ignore_ascii_case("assets"))
                && matches!(
                    name,
                    "objects" | "indexes" | "virtual" | "log_configs" | "skins"
                ))
        {
            continue;
        }
        if relative_depth > 1 && super::world_marker(lower.as_ref()) {
            return Ok(true);
        }
        if children.len() >= MAX_FILES {
            return Err(io::Error::other("Too many environment entries"));
        }
        children.push(child.path());
    }
    children.sort_unstable();
    for path in children {
        crate::operation::checkpoint().map_err(io::Error::other)?;
        let identity = Identity::read(&path)?;
        let relative = relative_name(root, &path)?;
        if identity.directory {
            if !visit(root, &path, depth + 1, out)? {
                if out.entries.len() >= MAX_FILES {
                    return Err(io::Error::other("Too many environment entries"));
                }
                out.entries.push(Entry {
                    path: relative,
                    kind: Kind::Directory,
                    len: 0,
                    sha256: None,
                    source: identity,
                    mod_state: None,
                });
            }
        } else {
            if out.entries.len() >= MAX_FILES {
                return Err(io::Error::other("Too many environment entries"));
            }
            out.bytes = out
                .bytes
                .checked_add(identity.len)
                .filter(|bytes| *bytes <= MAX_BYTES)
                .ok_or_else(|| io::Error::other("Environment inputs exceed 256 GiB"))?;
            let digest = hash_file(&path, &identity)?;
            let mod_state = mod_state(&relative);
            out.entries.push(Entry {
                path: relative,
                kind: Kind::File,
                len: identity.len,
                sha256: Some(digest),
                source: identity,
                mod_state,
            });
        }
    }
    Ok(false)
}

fn relative_name(root: &Path, path: &Path) -> io::Result<String> {
    let relative = path.strip_prefix(root).map_err(io::Error::other)?;
    let mut parts = Vec::new();
    for component in relative.components() {
        match component {
            Component::Normal(part) => parts.push(
                part.to_str()
                    .ok_or_else(|| io::Error::other("Invalid instance filename"))?,
            ),
            _ => return Err(io::Error::other("Invalid environment path")),
        }
    }
    Ok(parts.join("/"))
}

fn checked_path(root: &Path, relative: &str) -> io::Result<PathBuf> {
    if relative.is_empty() {
        return Err(io::Error::other("Invalid empty environment path"));
    }
    let mut path = root.to_owned();
    for part in relative.split('/') {
        if part.is_empty() || part == "." || part == ".." {
            return Err(io::Error::other("Invalid environment path"));
        }
        path.push(part);
    }
    Ok(path)
}

fn mod_state(relative: &str) -> Option<ModState> {
    let (parent, name) = relative.rsplit_once('/')?;
    if !parent.eq_ignore_ascii_case("mods") {
        return None;
    }
    if name.to_ascii_lowercase().ends_with(".jar.disabled") {
        Some(ModState::Disabled)
    } else if name.to_ascii_lowercase().ends_with(".jar") {
        Some(ModState::Enabled)
    } else {
        None
    }
}

fn hash_file(path: &Path, identity: &Identity) -> io::Result<String> {
    identity.verify(path)?;
    let file = crate::swap::mod_source(path)?;
    if identity.directory || Identity::from_metadata(file.metadata()?)? != *identity {
        return Err(io::Error::other(CHANGED));
    }
    let mut reader = file.take(identity.len.saturating_add(1));
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    let mut copied = 0u64;
    loop {
        crate::operation::checkpoint().map_err(io::Error::other)?;
        let count = reader.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        hash.update(&buffer[..count]);
        copied += count as u64;
    }
    if copied != identity.len {
        return Err(io::Error::other(CHANGED));
    }
    identity.verify(path)?;
    Ok(format!("{:x}", hash.finalize()))
}

pub(crate) fn verify(game: &Path, expected: &Manifest) -> Result<(), String> {
    crate::operation::checkpoint()?;
    if expected.format != FORMAT {
        return Err("Unsupported environment manifest version".into());
    }
    let actual = scan(game)?;
    if expected == &actual {
        Ok(())
    } else {
        Err(CHANGED.into())
    }
}

pub(crate) fn materialize(
    source: &Path,
    empty_destination: &Path,
    expected: &Manifest,
) -> Result<(), String> {
    crate::operation::checkpoint()?;
    verify_empty_destination(source, empty_destination).map_err(|error| error.to_string())?;
    verify_source_identities(source, expected)?;
    for entry in &expected.entries {
        crate::operation::checkpoint()?;
        let from = checked_path(source, &entry.path).map_err(|error| error.to_string())?;
        let to = checked_path(empty_destination, &entry.path).map_err(|error| error.to_string())?;
        match entry.kind {
            Kind::Directory => fs::create_dir(&to).map_err(|error| error.to_string())?,
            Kind::File => {
                if let Some(parent) = to.parent() {
                    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
                }
                copy_independent(&from, &to).map_err(|error| error.to_string())?;
                let copied = Identity::read(&to).map_err(|error| error.to_string())?;
                if copied.directory
                    || copied.len != entry.len
                    || hash_file(&to, &copied).map_err(|error| error.to_string())?
                        != *entry
                            .sha256
                            .as_ref()
                            .ok_or("Invalid environment manifest")?
                {
                    return Err("Copied environment did not verify".into());
                }
                #[cfg(unix)]
                if copied.device == entry.source.device && copied.inode == entry.source.inode {
                    return Err("Source and destination share a writable file".into());
                }
            }
        }
    }
    verify_source_identities(source, expected)?;
    verify_copy(empty_destination, expected)
}

fn verify_source_identities(source: &Path, expected: &Manifest) -> Result<(), String> {
    match &expected.root {
        None => match source.symlink_metadata() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            _ => return Err(CHANGED.into()),
        },
        Some(root) => root.verify(source).map_err(|error| error.to_string())?,
    }
    for entry in &expected.entries {
        crate::operation::checkpoint()?;
        entry
            .source
            .verify(&checked_path(source, &entry.path).map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub(crate) fn verify_copy(copy: &Path, expected: &Manifest) -> Result<(), String> {
    verify_staged_entries(copy, copy, expected, 0).map_err(|error| error.to_string())?;
    let actual = scan(copy)?;
    if expected.matches_copy(&actual) {
        Ok(())
    } else {
        Err("Copied environment does not match its manifest".into())
    }
}

fn verify_staged_entries(
    root: &Path,
    directory: &Path,
    expected: &Manifest,
    depth: usize,
) -> io::Result<()> {
    if depth >= MAX_DEPTH {
        return Err(io::Error::other(
            "Instance directory nesting exceeds 64 levels",
        ));
    }
    for child in fs::read_dir(directory)? {
        crate::operation::checkpoint().map_err(io::Error::other)?;
        let child = child?;
        // W1 owns and verifies selected worlds independently from this manifest.
        if depth == 0 && child.file_name().eq_ignore_ascii_case("saves") {
            continue;
        }
        let path = child.path();
        let relative = relative_name(root, &path)?;
        if !expected.contains(&relative) {
            return Err(io::Error::other(format!(
                "Unmanaged staged environment entry: {relative}"
            )));
        }
        let identity = Identity::read(&path)?;
        if identity.directory {
            verify_staged_entries(root, &path, expected, depth + 1)?;
        }
    }
    Ok(())
}

fn verify_empty_destination(source: &Path, destination: &Path) -> io::Result<()> {
    let source = match source.canonicalize() {
        Ok(path) => Some(path),
        Err(error) if error.kind() == io::ErrorKind::NotFound => None,
        Err(error) => return Err(error),
    };
    let meta = destination.symlink_metadata()?;
    let identity = Identity::from_metadata(meta)?;
    if !identity.directory || fs::read_dir(destination)?.next().transpose()?.is_some() {
        return Err(io::Error::other("Destination must be an empty directory"));
    }
    let destination = destination.canonicalize()?;
    if source
        .as_ref()
        .is_some_and(|source| destination.starts_with(source) || source.starts_with(&destination))
    {
        return Err(io::Error::other("Source and destination must be separate"));
    }
    Ok(())
}

fn copy_independent(source: &Path, destination: &Path) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        let source = CString::new(source.as_os_str().as_bytes())
            .map_err(|_| io::Error::other("Invalid source path"))?;
        let destination = CString::new(destination.as_os_str().as_bytes())
            .map_err(|_| io::Error::other("Invalid destination path"))?;
        // clonefile is copy-on-write and creates a distinct inode. Unsupported filesystems
        // report an error, in which case the ordinary byte copy remains correct.
        if unsafe { libc::clonefile(source.as_ptr(), destination.as_ptr(), 0) } == 0 {
            return Ok(());
        }
        let error = io::Error::last_os_error();
        if !matches!(error.raw_os_error(), Some(code) if code == libc::ENOTSUP || code == libc::EXDEV)
        {
            return Err(error);
        }
    }
    let mut input = crate::swap::mod_source(source)?;
    let mut output = File::create_new(destination)?;
    let mut buffer = [0; 64 * 1024];
    loop {
        crate::operation::checkpoint().map_err(io::Error::other)?;
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        output.write_all(&buffer[..count])?;
    }
    output.flush()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::AtomicBool};
    use tempfile::TempDir;

    fn fixture() -> (TempDir, PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("game");
        fs::create_dir(&game).unwrap();
        (root, game)
    }

    #[test]
    fn manifest_is_sorted_versioned_and_records_mod_state() {
        let (_root, game) = fixture();
        fs::create_dir_all(game.join("mods/nested")).unwrap();
        fs::write(game.join("mods/z.jar.disabled"), b"off").unwrap();
        fs::write(game.join("mods/a.jar"), b"on").unwrap();
        fs::write(game.join("mods/nested/library.jar"), b"nested").unwrap();
        fs::create_dir(game.join("config")).unwrap();
        fs::write(game.join("config/settings.toml"), b"answer=42").unwrap();
        fs::create_dir(game.join("global_packs")).unwrap();
        fs::write(game.join("global_packs/pack.zip"), b"pack").unwrap();
        fs::create_dir(game.join("openloader")).unwrap();
        fs::write(game.join("openloader/script.js"), b"script").unwrap();

        let manifest = scan(&game).unwrap();
        assert_eq!(manifest.format, FORMAT);
        assert_eq!(manifest.bytes(), 3 + 2 + 6 + 9 + 4 + 6);
        assert!(
            manifest
                .entries
                .windows(2)
                .all(|pair| pair[0].path < pair[1].path)
        );
        assert_eq!(
            manifest
                .entries
                .iter()
                .find(|e| e.path == "mods/a.jar")
                .unwrap()
                .mod_state,
            Some(ModState::Enabled)
        );
        assert_eq!(
            manifest
                .entries
                .iter()
                .find(|e| e.path == "mods/z.jar.disabled")
                .unwrap()
                .mod_state,
            Some(ModState::Disabled)
        );
        let encoded = manifest.serialized().unwrap();
        assert_eq!(
            serde_json::from_slice::<Manifest>(&encoded).unwrap(),
            manifest
        );
        assert_eq!(manifest.digest().unwrap().len(), 64);
    }

    #[test]
    fn absent_and_zero_file_sources_materialize() {
        let root = tempfile::tempdir().unwrap();
        let absent = root.path().join("absent");
        let destination = root.path().join("destination");
        fs::create_dir(&destination).unwrap();
        let manifest = scan(&absent).unwrap();
        materialize(&absent, &destination, &manifest).unwrap();
        assert_eq!(manifest.bytes(), 0);
        verify_copy(&destination, &manifest).unwrap();

        let empty = root.path().join("empty");
        fs::create_dir(&empty).unwrap();
        let empty_manifest = scan(&empty).unwrap();
        assert!(empty_manifest.entries.is_empty());
        verify(&empty, &empty_manifest).unwrap();
    }

    #[test]
    fn source_identity_detects_mutation_and_same_bytes_replacement() {
        let (_root, game) = fixture();
        fs::create_dir(game.join("mods")).unwrap();
        let jar = game.join("mods/example.jar");
        fs::write(&jar, b"one").unwrap();
        let manifest = scan(&game).unwrap();
        fs::write(&jar, b"two").unwrap();
        assert!(
            verify(&game, &manifest)
                .unwrap_err()
                .contains("source changed")
        );

        fs::write(&jar, b"one").unwrap();
        let manifest = scan(&game).unwrap();
        fs::remove_file(&jar).unwrap();
        fs::write(&jar, b"one").unwrap();
        assert!(verify(&game, &manifest).is_err());
    }

    #[test]
    fn copy_is_independent_and_ignores_worlds_and_private_state() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("game");
        let destination = root.path().join("destination");
        fs::create_dir_all(game.join("config/world/playerdata")).unwrap();
        fs::create_dir_all(game.join("saves/world")).unwrap();
        fs::create_dir_all(game.join("logs")).unwrap();
        fs::create_dir(&destination).unwrap();
        fs::write(game.join("config/kept.toml"), b"safe").unwrap();
        fs::write(game.join("config/credential.txt"), b"secret").unwrap();
        fs::write(game.join("config/world/level.dat"), b"world").unwrap();
        fs::write(game.join("config/world/playerdata/user.dat"), b"player").unwrap();
        fs::write(game.join("saves/world/level.dat"), b"save").unwrap();
        fs::write(game.join("logs/latest.log"), b"log").unwrap();

        let manifest = scan(&game).unwrap();
        materialize(&game, &destination, &manifest).unwrap();
        assert!(destination.join("config/kept.toml").is_file());
        assert!(!destination.join("config/credential.txt").exists());
        assert!(!destination.join("config/world").exists());
        assert!(!destination.join("saves").exists());
        fs::write(destination.join("config/kept.toml"), b"child").unwrap();
        assert_eq!(fs::read(game.join("config/kept.toml")).unwrap(), b"safe");
        assert!(verify_copy(&destination, &manifest).is_err());

        fs::write(destination.join("config/kept.toml"), b"safe").unwrap();
        fs::write(destination.join("config/credential.txt"), b"injected").unwrap();
        assert!(
            verify_copy(&destination, &manifest)
                .unwrap_err()
                .contains("Unmanaged staged")
        );
        fs::remove_file(destination.join("config/credential.txt")).unwrap();
        fs::create_dir(destination.join("saves")).unwrap();
        fs::write(destination.join("saves/receipt-owned-world"), b"world").unwrap();
        verify_copy(&destination, &manifest).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn links_are_rejected() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("game");
        fs::create_dir_all(game.join("config")).unwrap();
        fs::write(root.path().join("outside"), b"data").unwrap();
        symlink(root.path().join("outside"), game.join("config/alias")).unwrap();
        assert!(scan(&game).unwrap_err().contains("link"));

        fs::remove_file(game.join("config/alias")).unwrap();
        fs::write(game.join("config/original"), b"data").unwrap();
        fs::hard_link(game.join("config/original"), game.join("config/alias")).unwrap();
        assert!(scan(&game).is_err());
    }

    #[test]
    fn byte_limit_and_cancellation_stop_before_copy() {
        let (_root, game) = fixture();
        fs::create_dir(game.join("config")).unwrap();
        File::create(game.join("config/huge"))
            .unwrap()
            .set_len(MAX_BYTES + 1)
            .unwrap();
        assert!(scan(&game).unwrap_err().contains("256 GiB"));

        let cancelled = Arc::new(AtomicBool::new(true));
        let result = crate::operation::with_cancellation(cancelled, || scan(&game));
        assert_eq!(result.unwrap_err(), crate::operation::CANCELLED);
    }
}
