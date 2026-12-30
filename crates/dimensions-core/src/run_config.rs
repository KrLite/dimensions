//! Per-attempt launch snapshots and verified three-way publication of mutable game files.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    ffi::OsStr,
    fs::{self, File},
    io::{self, ErrorKind, Read, Seek, SeekFrom, Write},
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;
use uuid::Uuid;

const VERSION: u32 = 1;
pub(crate) const RUN_ROOT: &str = ".dimensions-run";
pub(crate) const RUN_GAME: &str = "game";
pub(crate) const STATE_FILE: &str = "config-merge.json";
pub(crate) const CONFLICT_DIR: &str = "config-conflicts";
const MAX_STATE: u64 = 4 * 1024 * 1024;
const MAX_FILES: usize = 20_000;
const MAX_FILE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
const MAX_TOTAL_BYTES: u64 = 8 * 1024 * 1024 * 1024;
const COW_THRESHOLD: u64 = 1024 * 1024;

const MUTABLE_FILES: &[&str] = &[
    "hotbar.nbt",
    "options.txt",
    "optionsof.txt",
    "optionsshaders.txt",
    "servers.dat",
];
const MUTABLE_DIRS: &[&str] = &[
    "config",
    "defaultconfigs",
    "resourcepacks",
    "screenshots",
    "shaderpacks",
];
// Pack inputs define the running environment. They are isolated for the
// attempt, but game-side changes are never treated as authoritative edits to
// the instance. In particular, a modified JAR is never written back.
const SNAPSHOT_ONLY_DIRS: &[&str] = &["global_packs", "kubejs", "mods", "openloader", "scripts"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub id: String,
    pub path: String,
    /// A durable copy of the source-side value at conflict detection. `None`
    /// means that side was absent.
    pub current: Option<PathBuf>,
    /// A durable copy of the session-side value.
    pub session: PathBuf,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
struct Fingerprint {
    len: u64,
    sha256: String,
}

#[derive(Clone, Deserialize, Serialize)]
struct StoredConflict {
    id: String,
    path: String,
    baseline: Option<Fingerprint>,
    current: Option<Fingerprint>,
    session: Fingerprint,
    current_payload: Option<String>,
    session_payload: String,
}

#[derive(Deserialize, Serialize)]
struct State {
    version: u32,
    game: String,
    baseline: BTreeMap<String, Fingerprint>,
    #[serde(default)]
    isolated: BTreeMap<String, Fingerprint>,
    #[serde(default)]
    pending: Vec<StoredConflict>,
    #[serde(default)]
    resolved: BTreeSet<String>,
    #[serde(default)]
    kept: BTreeMap<String, Fingerprint>,
}

#[derive(Default)]
struct Budget {
    files: usize,
    bytes: u64,
}

impl Budget {
    fn add(&mut self, len: u64) -> io::Result<()> {
        self.files = self
            .files
            .checked_add(1)
            .ok_or_else(|| io::Error::other("Too many launch files"))?;
        self.bytes = self
            .bytes
            .checked_add(len)
            .ok_or_else(|| io::Error::other("Launch files are too large"))?;
        if self.files > MAX_FILES || self.bytes > MAX_TOTAL_BYTES || len > MAX_FILE_BYTES {
            return Err(io::Error::other(
                "Launch files exceed the safe snapshot limit",
            ));
        }
        Ok(())
    }
}

struct StagedFile {
    path: PathBuf,
    keep: bool,
}

impl Drop for StagedFile {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

fn regular_dir(path: &Path) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if linked(&meta) || !meta.is_dir() {
        return Err(io::Error::other(format!(
            "Not a safe directory: {}",
            path.display()
        )));
    }
    Ok(())
}

fn regular_file(path: &Path) -> io::Result<()> {
    let meta = path.symlink_metadata()?;
    if linked(&meta) || !meta.is_file() {
        return Err(io::Error::other(format!(
            "Not a safe file: {}",
            path.display()
        )));
    }
    Ok(())
}

fn canonical_game(game: &Path) -> io::Result<PathBuf> {
    if !game.is_absolute()
        || game.components().any(|part| part == Component::ParentDir)
        || game.as_os_str().as_encoded_bytes().contains(&0)
    {
        return Err(io::Error::other(
            "The game path must be absolute and normalized",
        ));
    }
    let mut prefix = PathBuf::new();
    for component in game.components() {
        prefix.push(component);
        #[cfg(target_os = "macos")]
        if prefix == Path::new("/var") || prefix == Path::new("/tmp") {
            prefix = Path::new("/private").join(prefix.file_name().unwrap());
        }
        if matches!(component, Component::Prefix(_)) {
            continue;
        }
        let meta = prefix.symlink_metadata()?;
        if linked(&meta) {
            return Err(io::Error::other(format!(
                "The game path contains a link: {}",
                prefix.display()
            )));
        }
        if !meta.is_dir() {
            return Err(io::Error::other(format!(
                "Not a game directory: {}",
                prefix.display()
            )));
        }
    }
    game.canonicalize()
}

fn attempt_parent(game: &Path, run_dir: &Path) -> io::Result<PathBuf> {
    let game = canonical_game(game)?;
    if run_dir.file_name() != Some(OsStr::new(RUN_GAME)) {
        return Err(io::Error::other("Invalid launch game directory"));
    }
    let parent = run_dir
        .parent()
        .ok_or_else(|| io::Error::other("Invalid launch attempt directory"))?;
    let root = parent
        .parent()
        .ok_or_else(|| io::Error::other("Invalid launch attempt directory"))?;
    if parent.file_name().is_none() {
        return Err(io::Error::other(
            "The launch directory is outside this game",
        ));
    }
    regular_dir(root)?;
    regular_dir(parent)?;
    if root.canonicalize()? != game.join(RUN_ROOT) {
        return Err(io::Error::other(
            "The launch directory is outside this game",
        ));
    }
    Ok(parent.to_owned())
}

fn safe_name(name: &OsStr) -> io::Result<&str> {
    let name = name
        .to_str()
        .ok_or_else(|| io::Error::other("Launch filenames must be Unicode"))?;
    if name.is_empty() || name == "." || name == ".." || name.contains(['/', '\\', '\0']) {
        return Err(io::Error::other("Invalid launch filename"));
    }
    Ok(name)
}

fn excluded_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with(".dimensions")
        || matches!(
            lower.as_str(),
            "account.json"
                | "accounts.json"
                | "backup"
                | "backups"
                | "credential.json"
                | "credentials.json"
                | "launcher_accounts.json"
                | "launcher_profiles.json"
                | "saves"
                | "token.json"
                | "tokens.json"
                | "usercache.json"
                | "usernamecache.json"
        )
}

fn relative_join(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

fn validate_relative(relative: &str) -> io::Result<PathBuf> {
    validate_known_relative(relative, MUTABLE_FILES, MUTABLE_DIRS)
}

fn validate_isolated_relative(relative: &str) -> io::Result<PathBuf> {
    validate_known_relative(relative, &[], SNAPSHOT_ONLY_DIRS)
}

fn validate_known_relative(
    relative: &str,
    files: &[&str],
    directories: &[&str],
) -> io::Result<PathBuf> {
    if relative.is_empty() || relative.contains('\\') {
        return Err(io::Error::other("Invalid stored launch path"));
    }
    let path = Path::new(relative);
    if path.is_absolute()
        || path
            .components()
            .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(io::Error::other("Invalid stored launch path"));
    }
    let first = path
        .components()
        .next()
        .and_then(|part| match part {
            Component::Normal(name) => name.to_str(),
            _ => None,
        })
        .ok_or_else(|| io::Error::other("Invalid stored launch path"))?;
    if !files.contains(&first) && !directories.contains(&first) {
        return Err(io::Error::other("Stored path is outside known launch data"));
    }
    for part in path.components() {
        if let Component::Normal(name) = part
            && excluded_name(safe_name(name)?)
        {
            return Err(io::Error::other("Stored path enters private data"));
        }
    }
    Ok(path.to_owned())
}

fn environment_root(relative: &str) -> bool {
    matches!(
        relative.split('/').next(),
        Some("defaultconfigs" | "global_packs" | "kubejs" | "mods" | "openloader" | "scripts")
    )
}

fn omitted_disabled_mod(relative: &str, name: &str) -> bool {
    relative.split('/').next() == Some("mods") && name.ends_with(".jar.disabled")
}

#[cfg(unix)]
fn open_regular(path: &Path) -> io::Result<File> {
    use std::os::unix::fs::OpenOptionsExt;
    let file = File::options()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)?;
    if !file.metadata()?.is_file() {
        return Err(io::Error::other(format!("Not a file: {}", path.display())));
    }
    Ok(file)
}

#[cfg(windows)]
fn open_regular(path: &Path) -> io::Result<File> {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    use windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT;
    let file = File::options()
        .read(true)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    let meta = file.metadata()?;
    if !meta.is_file() || meta.file_attributes() & 0x400 != 0 {
        return Err(io::Error::other(format!(
            "Not a safe file: {}",
            path.display()
        )));
    }
    Ok(file)
}

#[cfg(not(any(unix, windows)))]
fn open_regular(path: &Path) -> io::Result<File> {
    regular_file(path)?;
    File::open(path)
}

fn digest_file(file: &mut File) -> io::Result<Fingerprint> {
    let before = file.metadata()?;
    let len = before.len();
    if len > MAX_FILE_BYTES {
        return Err(io::Error::other(
            "Launch file exceeds the safe snapshot limit",
        ));
    }
    file.seek(SeekFrom::Start(0))?;
    let mut digest = Sha256::new();
    if io::copy(&mut file.take(len + 1), &mut digest)? != len {
        return Err(io::Error::other("Launch file changed while being read"));
    }
    let after = file.metadata()?;
    if after.len() != len || after.modified().ok() != before.modified().ok() {
        return Err(io::Error::other("Launch file changed while being read"));
    }
    Ok(Fingerprint {
        len,
        sha256: format!("{:x}", digest.finalize()),
    })
}

fn fingerprint(path: &Path) -> io::Result<Option<Fingerprint>> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
        Ok(meta) if linked(&meta) || !meta.is_file() => Err(io::Error::other(format!(
            "Not a safe file: {}",
            path.display()
        ))),
        Ok(_) => open_regular(path)
            .and_then(|mut file| digest_file(&mut file))
            .map(Some),
    }
}

#[cfg(target_os = "macos")]
fn try_cow(source: &File, parent: &Path, destination: &Path) -> io::Result<bool> {
    use std::{ffi::CString, os::fd::AsRawFd, os::unix::ffi::OsStrExt};

    unsafe extern "C" {
        fn fclonefileat(srcfd: i32, dst_dirfd: i32, dst: *const libc::c_char, flags: u32) -> i32;
    }
    const CLONE_NOFOLLOW: u32 = 1;
    let directory = File::open(parent)?;
    let name = destination
        .file_name()
        .ok_or_else(|| io::Error::other("Invalid staged filename"))?;
    let name = CString::new(name.as_bytes())?;
    // SAFETY: Both descriptors and the NUL-terminated destination name remain
    // valid for the duration of this synchronous system call.
    let result = unsafe {
        fclonefileat(
            source.as_raw_fd(),
            directory.as_raw_fd(),
            name.as_ptr(),
            CLONE_NOFOLLOW,
        )
    };
    if result == 0 {
        return Ok(true);
    }
    let error = io::Error::last_os_error();
    match error.raw_os_error() {
        Some(libc::ENOTSUP | libc::EXDEV | libc::EINVAL | libc::EPERM) => Ok(false),
        _ => Err(error),
    }
}

#[cfg(not(target_os = "macos"))]
fn try_cow(_source: &File, _parent: &Path, _destination: &Path) -> io::Result<bool> {
    Ok(false)
}

fn staged_copy(source: &Path, parent: &Path) -> io::Result<(StagedFile, Fingerprint)> {
    regular_dir(parent)?;
    let mut source_file = open_regular(source)?;
    let before = digest_file(&mut source_file)?;
    let path = parent.join(format!(".dimensions-copy-{}", Uuid::now_v7()));
    let cloned = before.len >= COW_THRESHOLD && try_cow(&source_file, parent, &path)?;
    if !cloned {
        source_file.seek(SeekFrom::Start(0))?;
        let mut target = File::options().write(true).create_new(true).open(&path)?;
        let result = io::copy(&mut source_file, &mut target).and_then(|copied| {
            if copied != before.len {
                return Err(io::Error::other("Launch file changed while being copied"));
            }
            target.sync_all()
        });
        if let Err(error) = result {
            let _ = fs::remove_file(&path);
            return Err(error);
        }
    } else {
        open_regular(&path)?.sync_all()?;
    }
    let staged = StagedFile { path, keep: false };
    let copied = fingerprint(&staged.path)?
        .ok_or_else(|| io::Error::other("Staged launch file disappeared"))?;
    let after = digest_file(&mut source_file)?;
    if copied != before || after != before {
        return Err(io::Error::other("Launch file changed while being copied"));
    }
    Ok((staged, before))
}

fn sync_dir(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn create_safe_parents(root: &Path, relative: &Path) -> io::Result<PathBuf> {
    regular_dir(root)?;
    let mut current = root.to_owned();
    if let Some(parent) = relative.parent() {
        for part in parent.components() {
            let Component::Normal(name) = part else {
                return Err(io::Error::other("Invalid launch path"));
            };
            current.push(name);
            match current.symlink_metadata() {
                Ok(meta) if !linked(&meta) && meta.is_dir() => (),
                Ok(_) => return Err(io::Error::other("Unsafe launch destination")),
                Err(error) if error.kind() == ErrorKind::NotFound => fs::create_dir(&current)?,
                Err(error) => return Err(error),
            }
        }
    }
    Ok(root.join(relative))
}

#[cfg(target_os = "macos")]
fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    unsafe extern "C" {
        fn renamex_np(from: *const libc::c_char, to: *const libc::c_char, flags: u32) -> i32;
    }
    const RENAME_EXCL: u32 = 4;
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: Both path strings are NUL-terminated and live through the call.
    if unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_EXCL) } == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(target_os = "linux")]
fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    // SAFETY: Both path strings are valid for this synchronous syscall.
    let result = unsafe {
        libc::syscall(
            libc::SYS_renameat2,
            libc::AT_FDCWD,
            from.as_ptr(),
            libc::AT_FDCWD,
            to.as_ptr(),
            libc::RENAME_NOREPLACE,
        )
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn rename_noreplace(from: &Path, to: &Path) -> io::Result<()> {
    if to.symlink_metadata().is_ok() {
        return Err(io::Error::new(
            ErrorKind::AlreadyExists,
            "Destination exists",
        ));
    }
    fs::rename(from, to)
}

fn publish_copy(
    source: &Path,
    game: &Path,
    relative: &str,
    expected: Option<&Fingerprint>,
) -> io::Result<Fingerprint> {
    let relative_path = validate_relative(relative)?;
    let destination = create_safe_parents(game, &relative_path)?;
    let parent = destination.parent().unwrap();
    let (mut staged, copied) = staged_copy(source, parent)?;
    if fingerprint(&destination)?.as_ref() != expected {
        return Err(io::Error::other(format!(
            "{} changed before publication",
            destination.display()
        )));
    }
    if expected.is_some() {
        fs::rename(&staged.path, &destination)?;
    } else {
        rename_noreplace(&staged.path, &destination)?;
    }
    staged.keep = true;
    sync_dir(parent)?;
    if fingerprint(&destination)? != Some(copied.clone()) {
        return Err(io::Error::other(
            "Published launch file failed verification",
        ));
    }
    Ok(copied)
}

fn scan_tree(
    root: &Path,
    relative: &str,
    rows: &mut BTreeMap<String, Fingerprint>,
    budget: &mut Budget,
    strict_private: bool,
) -> io::Result<()> {
    let directory = root.join(relative);
    match directory.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
        Ok(meta) if linked(&meta) || !meta.is_dir() => {
            return Err(io::Error::other(format!(
                "Not a safe directory: {}",
                directory.display()
            )));
        }
        Ok(_) => (),
    }
    let mut entries = fs::read_dir(&directory)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = safe_name(&entry.file_name())?.to_owned();
        if excluded_name(&name) {
            if strict_private {
                return Err(io::Error::other(format!(
                    "Private data is not allowed in an environment input: {}",
                    entry.path().display()
                )));
            }
            continue;
        }
        let child_relative = relative_join(relative, &name);
        let kind = entry.file_type()?;
        #[cfg(windows)]
        if linked(&entry.metadata()?) {
            return Err(io::Error::other(format!(
                "Unexpected link: {}",
                entry.path().display()
            )));
        }
        if kind.is_symlink() {
            return Err(io::Error::other(format!(
                "Unexpected link: {}",
                entry.path().display()
            )));
        }
        if kind.is_dir() {
            scan_tree(root, &child_relative, rows, budget, strict_private)?;
        } else if kind.is_file() {
            let value = fingerprint(&entry.path())?
                .ok_or_else(|| io::Error::other("Launch file disappeared"))?;
            budget.add(value.len)?;
            rows.insert(child_relative, value);
        } else {
            return Err(io::Error::other(format!(
                "Unsupported launch entry: {}",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

fn scan_mutable(root: &Path) -> io::Result<BTreeMap<String, Fingerprint>> {
    regular_dir(root)?;
    let mut rows = BTreeMap::new();
    let mut budget = Budget::default();
    for name in MUTABLE_FILES {
        let path = root.join(name);
        if let Some(value) = fingerprint(&path)? {
            budget.add(value.len)?;
            rows.insert((*name).to_owned(), value);
        }
    }
    for name in MUTABLE_DIRS {
        scan_tree(root, name, &mut rows, &mut budget, environment_root(name))?;
    }
    Ok(rows)
}

fn snapshot_tree(
    source: &Path,
    destination: &Path,
    relative: &str,
    baseline: &mut BTreeMap<String, Fingerprint>,
    budget: &mut Budget,
    record: bool,
) -> io::Result<()> {
    let source_dir = source.join(relative);
    let destination_dir = destination.join(relative);
    match source_dir.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            fs::create_dir(&destination_dir)?;
            return Ok(());
        }
        Err(error) => return Err(error),
        Ok(meta) if linked(&meta) || !meta.is_dir() => {
            return Err(io::Error::other(format!(
                "Not a safe directory: {}",
                source_dir.display()
            )));
        }
        Ok(_) => fs::create_dir(&destination_dir)?,
    }
    let mut entries = fs::read_dir(&source_dir)?.collect::<Result<Vec<_>, _>>()?;
    entries.sort_by_key(fs::DirEntry::file_name);
    for entry in entries {
        let name = safe_name(&entry.file_name())?.to_owned();
        if excluded_name(&name) {
            if environment_root(relative) {
                return Err(io::Error::other(format!(
                    "Private data is not allowed in an environment input: {}",
                    entry.path().display()
                )));
            }
            continue;
        }
        let child_relative = relative_join(relative, &name);
        let kind = entry.file_type()?;
        #[cfg(windows)]
        if linked(&entry.metadata()?) {
            return Err(io::Error::other(format!(
                "Unexpected link: {}",
                entry.path().display()
            )));
        }
        if kind.is_symlink() {
            return Err(io::Error::other(format!(
                "Unexpected link: {}",
                entry.path().display()
            )));
        }
        if kind.is_dir() {
            snapshot_tree(
                source,
                destination,
                &child_relative,
                baseline,
                budget,
                record,
            )?;
        } else if kind.is_file() {
            if omitted_disabled_mod(relative, &name) {
                continue;
            }
            let target_parent = destination.join(relative);
            let (mut staged, value) = staged_copy(&entry.path(), &target_parent)?;
            budget.add(value.len)?;
            let target = destination.join(&child_relative);
            rename_noreplace(&staged.path, &target)?;
            staged.keep = true;
            sync_dir(&target_parent)?;
            if record {
                baseline.insert(child_relative, value);
            }
        } else {
            return Err(io::Error::other(format!(
                "Unsupported launch entry: {}",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

fn snapshot_file(
    source: &Path,
    destination: &Path,
    relative: &str,
    baseline: &mut BTreeMap<String, Fingerprint>,
    budget: &mut Budget,
) -> io::Result<()> {
    let source = source.join(relative);
    if source
        .symlink_metadata()
        .is_err_and(|error| error.kind() == ErrorKind::NotFound)
    {
        return Ok(());
    }
    regular_file(&source)?;
    let (mut staged, value) = staged_copy(&source, destination)?;
    budget.add(value.len)?;
    rename_noreplace(&staged.path, &destination.join(relative))?;
    staged.keep = true;
    sync_dir(destination)?;
    baseline.insert(relative.to_owned(), value);
    Ok(())
}

fn state_path(parent: &Path) -> PathBuf {
    parent.join(STATE_FILE)
}

fn write_state(parent: &Path, state: &State, replace: bool) -> io::Result<()> {
    let mut staged = NamedTempFile::new_in(parent)?;
    serde_json::to_writer(&mut staged, state)?;
    staged.flush()?;
    staged.as_file().sync_all()?;
    if replace {
        staged
            .persist(state_path(parent))
            .map_err(|error| error.error)?;
    } else {
        staged
            .persist_noclobber(state_path(parent))
            .map_err(|error| error.error)?;
    }
    sync_dir(parent)
}

fn load_state(parent: &Path, game: &Path) -> io::Result<State> {
    let path = state_path(parent);
    regular_file(&path)?;
    let file = File::open(path)?;
    if file.metadata()?.len() > MAX_STATE {
        return Err(io::Error::other("Launch merge state is too large"));
    }
    let mut state: State = serde_json::from_reader(file.take(MAX_STATE + 1))?;
    let canonical = canonical_game(game)?;
    if state.version != VERSION || state.game != canonical.to_string_lossy() {
        return Err(io::Error::other(
            "Unsupported or mismatched launch merge state",
        ));
    }
    for path in state.baseline.keys() {
        validate_relative(path)?;
    }
    for path in state.isolated.keys() {
        validate_isolated_relative(path)?;
    }
    for path in state.kept.keys() {
        validate_relative(path)?;
    }
    let mut ids = BTreeSet::new();
    for conflict in &state.pending {
        validate_relative(&conflict.path)?;
        if !ids.insert(&conflict.id)
            || conflict.id.is_empty()
            || conflict.session_payload.contains(['/', '\\'])
            || conflict
                .current_payload
                .as_ref()
                .is_some_and(|name| name.contains(['/', '\\']))
        {
            return Err(io::Error::other("Invalid launch conflict state"));
        }
    }
    state.resolved.retain(|id| !id.is_empty());
    Ok(state)
}

fn public_conflict(parent: &Path, stored: &StoredConflict) -> Conflict {
    let root = parent.join(CONFLICT_DIR).join(&stored.id);
    Conflict {
        id: stored.id.clone(),
        path: stored.path.clone(),
        current: stored.current_payload.as_ref().map(|name| root.join(name)),
        session: root.join(&stored.session_payload),
    }
}

/// Creates the per-attempt JVM-visible game directory and snapshots only the
/// bounded launch inputs. The attempt parent must already exist so the caller
/// can durably record lifecycle intent first.
pub fn prepare(game: &Path, run_dir: &Path) -> Result<(), String> {
    (|| -> io::Result<()> {
        let game = canonical_game(game)?;
        let parent = attempt_parent(&game, run_dir)?;
        if state_path(&parent).symlink_metadata().is_ok() || run_dir.symlink_metadata().is_ok() {
            return Err(io::Error::new(
                ErrorKind::AlreadyExists,
                "This launch attempt was already prepared",
            ));
        }
        fs::create_dir(run_dir)?;
        let mut baseline = BTreeMap::new();
        let mut isolated = BTreeMap::new();
        let mut budget = Budget::default();
        for name in MUTABLE_FILES {
            snapshot_file(&game, run_dir, name, &mut baseline, &mut budget)?;
        }
        for name in MUTABLE_DIRS {
            snapshot_tree(&game, run_dir, name, &mut baseline, &mut budget, true)?;
        }
        for name in SNAPSHOT_ONLY_DIRS {
            snapshot_tree(&game, run_dir, name, &mut isolated, &mut budget, true)?;
        }
        let state = State {
            version: VERSION,
            game: game.to_string_lossy().into_owned(),
            baseline,
            isolated,
            pending: Vec::new(),
            resolved: BTreeSet::new(),
            kept: BTreeMap::new(),
        };
        write_state(&parent, &state, false)
    })()
    .map_err(|error| error.to_string())
}

fn preserve_conflict(
    game: &Path,
    run_dir: &Path,
    parent: &Path,
    path: &str,
    baseline: Option<Fingerprint>,
    current: Option<Fingerprint>,
    session: Fingerprint,
) -> io::Result<StoredConflict> {
    let id = Uuid::now_v7().to_string();
    let root = parent.join(CONFLICT_DIR);
    match root.symlink_metadata() {
        Ok(meta) if !linked(&meta) && meta.is_dir() => (),
        Ok(_) => return Err(io::Error::other("Unsafe launch conflict directory")),
        Err(error) if error.kind() == ErrorKind::NotFound => fs::create_dir(&root)?,
        Err(error) => return Err(error),
    }
    let payload = root.join(&id);
    fs::create_dir(&payload)?;
    let session_name = "session".to_owned();
    let (mut staged, copied_session) =
        staged_copy(&run_dir.join(validate_relative(path)?), &payload)?;
    if copied_session != session {
        return Err(io::Error::other(
            "Session file changed during conflict preservation",
        ));
    }
    rename_noreplace(&staged.path, &payload.join(&session_name))?;
    staged.keep = true;
    let current_name = if let Some(expected) = &current {
        let name = "current".to_owned();
        let (mut staged, copied_current) =
            staged_copy(&game.join(validate_relative(path)?), &payload)?;
        if &copied_current != expected {
            return Err(io::Error::other(
                "Source file changed during conflict preservation",
            ));
        }
        rename_noreplace(&staged.path, &payload.join(&name))?;
        staged.keep = true;
        Some(name)
    } else {
        None
    };
    sync_dir(&payload)?;
    sync_dir(&root)?;
    Ok(StoredConflict {
        id,
        path: path.to_owned(),
        baseline,
        current,
        session,
        current_payload: current_name,
        session_payload: session_name,
    })
}

fn merge_inner(
    game: &Path,
    run_dir: &Path,
    interrupt_after: Option<usize>,
) -> Result<Vec<Conflict>, String> {
    (|| -> io::Result<Vec<Conflict>> {
        let game = canonical_game(game)?;
        let parent = attempt_parent(&game, run_dir)?;
        regular_dir(run_dir)?;
        let mut state = load_state(&parent, &game)?;
        let current = scan_mutable(&game)?;
        let session = scan_mutable(run_dir)?;
        let pending_paths = state
            .pending
            .iter()
            .map(|row| row.path.clone())
            .collect::<BTreeSet<_>>();
        let mut paths = state.baseline.keys().cloned().collect::<BTreeSet<_>>();
        paths.extend(current.keys().cloned());
        paths.extend(session.keys().cloned());
        let mut published = 0usize;
        for path in paths {
            if pending_paths.contains(path.as_str()) {
                continue;
            }
            let baseline = state.baseline.get(&path);
            let source = current.get(&path);
            let result = session.get(&path);
            let source_changed = source != baseline;
            let session_changed = result != baseline;
            if !session_changed || result.is_none() || state.kept.get(&path) == result {
                continue;
            }
            if !source_changed {
                publish_copy(
                    &run_dir.join(validate_relative(&path)?),
                    &game,
                    &path,
                    source,
                )?;
                published += 1;
                if interrupt_after.is_some_and(|limit| published >= limit) {
                    return Err(io::Error::new(
                        ErrorKind::Interrupted,
                        "merge interrupted for test",
                    ));
                }
            } else if source != result {
                let conflict = preserve_conflict(
                    &game,
                    run_dir,
                    &parent,
                    &path,
                    baseline.cloned(),
                    source.cloned(),
                    result.cloned().unwrap(),
                )?;
                state.pending.push(conflict);
                write_state(&parent, &state, true)?;
            }
        }
        Ok(state
            .pending
            .iter()
            .map(|row| public_conflict(&parent, row))
            .collect())
    })()
    .map_err(|error| error.to_string())
}

/// Three-way merges session results against the launch baseline and current
/// instance state. Deletions and modified mod JARs are never propagated.
pub fn merge(game: &Path, run_dir: &Path) -> Result<Vec<Conflict>, String> {
    merge_inner(game, run_dir, None)
}

fn attempt_dirs(game: &Path) -> io::Result<Vec<PathBuf>> {
    let game = canonical_game(game)?;
    let root = game.join(RUN_ROOT);
    match root.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
        Ok(meta) if linked(&meta) || !meta.is_dir() => {
            return Err(io::Error::other("Unsafe launch attempts directory"));
        }
        Ok(_) => (),
    }
    let mut attempts = Vec::new();
    for entry in fs::read_dir(root)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_symlink() || !kind.is_dir() {
            return Err(io::Error::other("Unsafe launch attempt entry"));
        }
        if state_path(&entry.path()).try_exists()? {
            attempts.push(entry.path());
        }
    }
    attempts.sort();
    Ok(attempts)
}

/// Returns every unresolved merge conflict for this game across retained
/// attempts. Payload paths remain valid until the caller removes that attempt.
pub fn conflicts(game: &Path) -> Result<Vec<Conflict>, String> {
    (|| -> io::Result<Vec<Conflict>> {
        let game = canonical_game(game)?;
        let mut rows = Vec::new();
        for parent in attempt_dirs(&game)? {
            let state = load_state(&parent, &game)?;
            rows.extend(
                state
                    .pending
                    .iter()
                    .map(|stored| public_conflict(&parent, stored)),
            );
        }
        Ok(rows)
    })()
    .map_err(|error| error.to_string())
}

fn inspect_unclassified_tree(root: &Path) -> io::Result<()> {
    let mut pending = vec![root.to_owned()];
    let mut entries = 0usize;
    while let Some(path) = pending.pop() {
        let meta = path.symlink_metadata()?;
        if linked(&meta) {
            return Err(io::Error::other(format!(
                "Unclassified output contains a link: {}",
                path.display()
            )));
        }
        if meta.is_file() {
            entries += 1;
        } else if meta.is_dir() {
            for entry in fs::read_dir(&path)? {
                let entry = entry?;
                let file_name = entry.file_name();
                let name = safe_name(&file_name)?;
                if excluded_name(name) {
                    return Err(io::Error::other(format!(
                        "Unclassified output contains private data: {}",
                        entry.path().display()
                    )));
                }
                pending.push(entry.path());
                entries += 1;
            }
        } else {
            return Err(io::Error::other(format!(
                "Unclassified output contains a special file: {}",
                path.display()
            )));
        }
        if entries > MAX_FILES {
            return Err(io::Error::other("Too many unclassified launch outputs"));
        }
    }
    Ok(())
}

fn game_from_run(run_dir: &Path) -> io::Result<(PathBuf, PathBuf)> {
    let parent = run_dir
        .parent()
        .ok_or_else(|| io::Error::other("Invalid launch attempt directory"))?;
    let root = parent
        .parent()
        .ok_or_else(|| io::Error::other("Invalid launch attempt directory"))?;
    if root.file_name() != Some(OsStr::new(RUN_ROOT)) {
        return Err(io::Error::other("Invalid launch attempts directory"));
    }
    let game = root
        .parent()
        .ok_or_else(|| io::Error::other("Invalid game directory"))?;
    let parent = attempt_parent(game, run_dir)?;
    Ok((game.to_owned(), parent))
}

/// Returns paths relative to `run_dir` that the automatic merge deliberately
/// does not consume: unknown safe top-level outputs and changed/new files in
/// isolated pack-input roots. The caller can present or preserve them before
/// retiring the attempt. JVM scratch data under `.dimensions-temp` and the
/// separately managed `saves` projection are omitted.
pub fn unclassified(run_dir: &Path) -> Result<Vec<PathBuf>, String> {
    (|| -> io::Result<Vec<PathBuf>> {
        regular_dir(run_dir)?;
        let (game, parent) = game_from_run(run_dir)?;
        let state = load_state(&parent, &game)?;
        let mut rows = BTreeSet::new();
        let known = MUTABLE_FILES
            .iter()
            .chain(MUTABLE_DIRS)
            .chain(SNAPSHOT_ONLY_DIRS)
            .copied()
            .collect::<BTreeSet<_>>();
        for entry in fs::read_dir(run_dir)? {
            let entry = entry?;
            let file_name = entry.file_name();
            let name = safe_name(&file_name)?;
            if known.contains(name) || name == "saves" || name == ".dimensions-temp" {
                continue;
            }
            inspect_unclassified_tree(&entry.path())?;
            rows.insert(PathBuf::from(name));
        }

        let mut current = BTreeMap::new();
        let mut budget = Budget::default();
        for name in SNAPSHOT_ONLY_DIRS {
            scan_tree(
                run_dir,
                name,
                &mut current,
                &mut budget,
                environment_root(name),
            )?;
        }
        for (path, value) in current {
            if state.isolated.get(&path) != Some(&value) {
                rows.insert(validate_isolated_relative(&path)?);
            }
        }
        Ok(rows.into_iter().collect())
    })()
    .map_err(|error| error.to_string())
}

/// Resolves one durable conflict. Accepting the session is allowed only while
/// the source still matches the value recorded at conflict detection. Keeping
/// the current side never writes to the instance.
pub fn resolve(game: &Path, id: &str, accept_session: bool) -> Result<(), String> {
    (|| -> io::Result<()> {
        let game = canonical_game(game)?;
        for parent in attempt_dirs(&game)? {
            let mut state = load_state(&parent, &game)?;
            if state.resolved.contains(id) {
                return Ok(());
            }
            let Some(index) = state.pending.iter().position(|row| row.id == id) else {
                continue;
            };
            let row = state.pending[index].clone();
            if accept_session {
                let relative = validate_relative(&row.path)?;
                let current = fingerprint(&game.join(&relative))?;
                let payload = parent
                    .join(CONFLICT_DIR)
                    .join(&row.id)
                    .join(&row.session_payload);
                let session = fingerprint(&payload)?
                    .ok_or_else(|| io::Error::other("Missing preserved session conflict data"))?;
                if session != row.session {
                    return Err(io::Error::other("Preserved session conflict data changed"));
                }
                if current.as_ref() != Some(&row.session) {
                    if current != row.current {
                        return Err(io::Error::other(
                            "The source changed after conflict detection; keeping newer data",
                        ));
                    }
                    publish_copy(&payload, &game, &row.path, current.as_ref())?;
                }
            } else {
                state.kept.insert(row.path.clone(), row.session.clone());
            }
            state.pending.remove(index);
            state.resolved.insert(id.to_owned());
            write_state(&parent, &state, true)?;
            return Ok(());
        }
        Err(io::Error::new(
            ErrorKind::NotFound,
            "Unknown launch merge conflict",
        ))
    })()
    .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests;
