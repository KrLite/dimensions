use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha512};
use std::{
    collections::HashSet,
    fs::{self, File},
    io::{self, ErrorKind, Read},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;

const CHANGED: &str = "The mod files changed. Recovery was stopped safely.";
const UNDO: &str = ".dimensions-undo.json";
const INTENT: &str = ".dimensions-mod-intent.json";
const BACKUPS: &str = ".dimensions-backups";
const VERSION: u32 = 1;
const MAX_RECORD: u64 = 256 * 1024;

#[derive(Clone, Serialize, Deserialize)]
struct Jar {
    name: String,
    hash: String,
}

// Keep this shape compatible with receipts written before durable intents existed.
#[derive(Clone, Serialize, Deserialize)]
struct Record {
    backup: String,
    old: Jar,
    added: Vec<Jar>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    previous: Option<Jar>,
    #[serde(default)]
    identified: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
#[serde(rename_all = "snake_case")]
enum Root {
    Game,
    Mods,
    Backup,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
struct Location {
    root: Root,
    name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub(crate) struct Identity {
    len: u64,
    sha512: String,
    created_secs: u64,
    created_nanos: u32,
    #[cfg(unix)]
    device: u64,
    #[cfg(unix)]
    inode: u64,
    #[cfg(target_os = "macos")]
    generation: u32,
    #[cfg(windows)]
    volume: u64,
    #[cfg(windows)]
    index: u64,
}

#[derive(Clone, Serialize, Deserialize)]
struct Movement {
    from: Location,
    to: Location,
    file: Identity,
    #[serde(default)]
    copy: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct StoredFile {
    at: Location,
    file: Identity,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Commit {
    Keep,
    Remove { file: StoredFile },
}

#[derive(Clone, Serialize, Deserialize)]
struct Intent {
    version: u32,
    id: String,
    instance: String,
    moves: Vec<Movement>,
    #[serde(default)]
    discard: Vec<StoredFile>,
    commit: Commit,
    #[serde(default)]
    remove_backup: bool,
}

impl Identity {
    pub(crate) fn same_content(&self, other: &Self) -> bool {
        self.len == other.len && self.sha512 == other.sha512
    }
}

fn regular(path: &Path, dir: bool) -> io::Result<fs::Metadata> {
    let metadata = path.symlink_metadata()?;
    #[cfg(windows)]
    let linked = std::os::windows::fs::MetadataExt::file_attributes(&metadata) & 0x400 != 0;
    #[cfg(not(windows))]
    let linked = metadata.is_symlink();
    if linked
        || !(if dir {
            metadata.is_dir()
        } else {
            metadata.is_file()
        })
    {
        return Err(io::Error::other(CHANGED));
    }
    Ok(metadata)
}

fn digest(path: &Path, len: u64) -> io::Result<String> {
    if len > 256 * 1024 * 1024 {
        return Err(io::Error::other(CHANGED));
    }
    let mut sha = Sha512::new();
    if io::copy(&mut File::open(path)?.take(len + 1), &mut sha)? != len {
        return Err(io::Error::other(CHANGED));
    }
    Ok(format!("{:x}", sha.finalize()))
}

/// Only the private receipt anchor may share a live JAR's identity. A copy
/// of the game environment must still create an independent destination.
pub(crate) fn mod_source(path: &Path) -> io::Result<File> {
    let metadata = regular(path, false)?;
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(
        &mut options,
        libc::O_NOFOLLOW | libc::O_NONBLOCK,
    );
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(
        &mut options,
        windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
    );
    let file = options.open(path)?;
    #[cfg(unix)]
    let links = {
        use std::os::unix::fs::MetadataExt;
        let opened = file.metadata()?;
        if metadata.dev() != opened.dev() || metadata.ino() != opened.ino() {
            return Err(io::Error::other(CHANGED));
        }
        opened.nlink()
    };
    #[cfg(windows)]
    let links = {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, GetFileInformationByHandle,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: The borrowed handle and output buffer live through the call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if metadata.len() != file.metadata()?.len()
            || info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0
        {
            return Err(io::Error::other(CHANGED));
        }
        info.nNumberOfLinks
    };
    if links == 1 {
        return Ok(file);
    }
    let mods = path.parent().ok_or_else(|| io::Error::other(CHANGED))?;
    if links != 2 || mods.file_name() != Some("mods".as_ref()) {
        return Err(io::Error::other(CHANGED));
    }
    let game = mods.parent().unwrap();
    let receipt = game.join(UNDO);
    if regular(&receipt, false)?.len() > 128 * 1024 {
        return Err(io::Error::other(CHANGED));
    }
    let record: Record = serde_json::from_reader(File::open(receipt)?.take(128 * 1024))?;
    if !record.identified
        || uuid::Uuid::parse_str(&record.backup).is_err()
        || record.added.len() > 64
    {
        return Err(io::Error::other(CHANGED));
    }
    let backups = game.join(BACKUPS);
    regular(&backups, true)?;
    let backup = backups.join(record.backup);
    regular(&backup, true)?;
    let name = path
        .file_name()
        .and_then(|s| s.to_str())
        .ok_or_else(|| io::Error::other(CHANGED))?;
    let index = record
        .added
        .iter()
        .position(|jar| name == jar.name || name.strip_suffix(".disabled") == Some(&jar.name))
        .ok_or_else(|| io::Error::other(CHANGED))?;
    let anchor = backup.join(format!("added-{index}"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        let m = regular(&anchor, false)?;
        if m.dev() != metadata.dev() || m.ino() != metadata.ino() {
            return Err(io::Error::other(CHANGED));
        }
    }
    #[cfg(windows)]
    if windows_identity(&anchor, false)? != windows_identity(path, false)? {
        return Err(io::Error::other(CHANGED));
    }
    Ok(file)
}

pub(crate) fn identity(path: &Path) -> io::Result<Identity> {
    let before = regular(path, false)?;
    let created = before
        .created()?
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|_| io::Error::other(CHANGED))?;
    #[cfg(windows)]
    let before_id = windows_identity(path, false)?;
    let len = before.len();
    let sha512 = digest(path, len)?;
    let after = regular(path, false)?;
    if after.len() != len
        || after
            .created()?
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| io::Error::other(CHANGED))?
            != created
    {
        return Err(io::Error::other(CHANGED));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if before.dev() != after.dev() || before.ino() != after.ino() {
            return Err(io::Error::other(CHANGED));
        }
        #[cfg(target_os = "macos")]
        if std::os::macos::fs::MetadataExt::st_gen(&before)
            != std::os::macos::fs::MetadataExt::st_gen(&after)
        {
            return Err(io::Error::other(CHANGED));
        }
        Ok(Identity {
            len,
            sha512,
            created_secs: created.as_secs(),
            created_nanos: created.subsec_nanos(),
            device: before.dev(),
            inode: before.ino(),
            #[cfg(target_os = "macos")]
            generation: std::os::macos::fs::MetadataExt::st_gen(&before),
        })
    }
    #[cfg(windows)]
    {
        let after_id = windows_identity(path, false)?;
        if before_id != after_id {
            return Err(io::Error::other(CHANGED));
        }
        Ok(Identity {
            len,
            sha512,
            created_secs: created.as_secs(),
            created_nanos: created.subsec_nanos(),
            volume: before_id.0,
            index: before_id.1,
        })
    }
    #[cfg(not(any(unix, windows)))]
    {
        compile_error!("durable mod transactions require platform file identity support");
    }
}

fn check_jar_name(name: &str) -> io::Result<()> {
    if name.starts_with('.')
        || !name.ends_with(".jar")
        || name.contains(['/', '\\', ':', '\0'])
        || name.len() > 255
    {
        return Err(io::Error::other(CHANGED));
    }
    Ok(())
}

#[cfg(windows)]
fn windows_identity(path: &Path, directory: bool) -> io::Result<(u64, u64)> {
    use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
    use windows_sys::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
        GetFileInformationByHandle,
    };
    let mut options = File::options();
    options
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE)
        .custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT
                | if directory {
                    FILE_FLAG_BACKUP_SEMANTICS
                } else {
                    0
                },
        );
    let file = options.open(path)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: `file` remains open during the synchronous metadata query.
    if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok((
        u64::from(info.dwVolumeSerialNumber),
        (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
    ))
}

pub(crate) fn instance_binding(game: &Path) -> io::Result<String> {
    #[cfg(unix)]
    {
        let metadata = regular(game, true)?;
        use std::os::unix::fs::MetadataExt;
        #[cfg(target_os = "macos")]
        return Ok(format!(
            "unix:{}:{}:{}",
            metadata.dev(),
            metadata.ino(),
            std::os::macos::fs::MetadataExt::st_gen(&metadata)
        ));
        #[cfg(not(target_os = "macos"))]
        Ok(format!("unix:{}:{}", metadata.dev(), metadata.ino()))
    }
    #[cfg(windows)]
    {
        regular(game, true)?;
        let (volume, index) = windows_identity(game, true)?;
        Ok(format!("windows:{volume}:{index}"))
    }
}

fn check_component(name: &str) -> io::Result<()> {
    if name.is_empty()
        || matches!(name, "." | "..")
        || name.contains(['/', '\\', ':', '\0'])
        || name.chars().any(char::is_control)
        || name.len() > 255
    {
        return Err(io::Error::other(CHANGED));
    }
    Ok(())
}

pub(crate) fn sync_dir(path: &Path) -> io::Result<()> {
    #[cfg(unix)]
    File::open(path)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}

fn location(root: Root, path: &Path, game: &Path, id: &str) -> io::Result<Location> {
    let parent = match root {
        Root::Game => game.to_path_buf(),
        Root::Mods => game.join("mods"),
        Root::Backup => game.join(BACKUPS).join(id),
    };
    if path.parent() != Some(parent.as_path()) {
        return Err(io::Error::other(CHANGED));
    }
    let name = path
        .file_name()
        .and_then(|part| part.to_str())
        .ok_or_else(|| io::Error::other(CHANGED))?;
    check_component(name)?;
    Ok(Location {
        root,
        name: name.to_owned(),
    })
}

fn path(game: &Path, id: &str, location: &Location) -> io::Result<PathBuf> {
    check_component(&location.name)?;
    match location.root {
        Root::Game => Ok(game.join(&location.name)),
        Root::Mods => Ok(game.join("mods").join(&location.name)),
        Root::Backup => {
            if uuid::Uuid::parse_str(id).is_err() {
                return Err(io::Error::other(CHANGED));
            }
            Ok(game.join(BACKUPS).join(id).join(&location.name))
        }
    }
}

fn valid_jar_or_disabled(name: &str) -> bool {
    let jar = name.strip_suffix(".disabled").unwrap_or(name);
    check_jar_name(jar).is_ok() && name.len() <= 255
}

fn staging(name: &str) -> bool {
    name.starts_with('.') && name.len() <= 255 && check_component(name).is_ok()
}

fn validate_intent(game: &Path, intent: &Intent) -> io::Result<()> {
    if intent.version != VERSION
        || uuid::Uuid::parse_str(&intent.id).is_err()
        || intent.instance != instance_binding(game)?
        || intent.moves.is_empty()
        || intent.moves.len() > 128
        || intent.discard.len() > 128
    {
        return Err(io::Error::other(CHANGED));
    }
    for movement in &intent.moves {
        let allowed = match (&movement.from.root, &movement.to.root) {
            (Root::Mods, Root::Mods) => {
                (staging(&movement.from.name) && check_jar_name(&movement.to.name).is_ok())
                    || (valid_jar_or_disabled(&movement.from.name)
                        && valid_jar_or_disabled(&movement.to.name))
            }
            (Root::Mods, Root::Backup) => {
                (valid_jar_or_disabled(&movement.from.name) || staging(&movement.from.name))
                    && (valid_jar_or_disabled(&movement.to.name)
                        || ["replaced-", "anchor-", "added-"].iter().any(|prefix| {
                            movement.to.name.strip_prefix(prefix).is_some_and(|suffix| {
                                !suffix.is_empty()
                                    && suffix.bytes().all(|byte| byte.is_ascii_digit())
                            })
                        }))
            }
            (Root::Backup, Root::Mods) => {
                valid_jar_or_disabled(&movement.from.name)
                    && valid_jar_or_disabled(&movement.to.name)
            }
            (Root::Game, Root::Game) => staging(&movement.from.name) && movement.to.name == UNDO,
            (Root::Game, Root::Backup) => {
                movement.from.name == UNDO
                    && matches!(
                        movement.to.name.as_str(),
                        "previous-receipt" | "current-receipt"
                    )
            }
            (Root::Backup, Root::Game) => {
                movement.from.name == "previous-receipt" && movement.to.name == UNDO
            }
            _ => false,
        };
        if !allowed {
            return Err(io::Error::other(CHANGED));
        }
    }
    for stored in &intent.discard {
        if stored.at.root != Root::Backup
            || !(stored.at.name.starts_with("replaced-")
                || stored.at.name.starts_with("anchor-")
                || stored.at.name.starts_with("added-")
                || stored.at.name == "current-receipt")
        {
            return Err(io::Error::other(CHANGED));
        }
    }
    if let Commit::Remove { file } = &intent.commit
        && (file.at.root != Root::Game || file.at.name != UNDO)
    {
        return Err(io::Error::other(CHANGED));
    }
    Ok(())
}

fn state(path: &Path, expected: &Identity) -> io::Result<Option<bool>> {
    match path.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
        Ok(_) => Ok(Some(identity(path)? == *expected)),
    }
}

#[cfg(test)]
#[expect(
    clippy::exit,
    reason = "The child must exit without running temporary-file destructors at a journal boundary"
)]
fn fault() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static STEP: AtomicUsize = AtomicUsize::new(0);
    let Ok(target) = std::env::var("DIMENSIONS_MOD_ABORT_AT") else {
        return;
    };
    let step = STEP.fetch_add(1, Ordering::SeqCst) + 1;
    if target.parse::<usize>() == Ok(step) {
        std::process::exit(197);
    }
}

#[cfg(not(test))]
fn fault() {}

fn create_dir(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Ok(()) => {
            sync_dir(path.parent().ok_or_else(|| io::Error::other(CHANGED))?)?;
            fault();
            Ok(())
        }
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            regular(path, true)?;
            Ok(())
        }
        Err(error) => Err(error),
    }
}

fn prepare_roots(game: &Path, intent: &Intent) -> io::Result<()> {
    regular(game, true)?;
    regular(&game.join("mods"), true)?;
    let uses_backup =
        intent.moves.iter().any(|item| {
            matches!(item.from.root, Root::Backup) || matches!(item.to.root, Root::Backup)
        }) || intent
            .discard
            .iter()
            .any(|item| matches!(item.at.root, Root::Backup));
    if uses_backup {
        let backups = game.join(BACKUPS);
        create_dir(&backups)?;
        create_dir(&backups.join(&intent.id))?;
    }
    Ok(())
}

fn move_one(
    game: &Path,
    id: &str,
    movement: &Movement,
    destination_is_discarded: bool,
) -> io::Result<()> {
    let from = path(game, id, &movement.from)?;
    let to = path(game, id, &movement.to)?;
    let source = state(&from, &movement.file)?;
    let destination = state(&to, &movement.file)?;
    match (source, destination) {
        (Some(true), None) => {
            fs::hard_link(&from, &to)?;
            sync_dir(to.parent().ok_or_else(|| io::Error::other(CHANGED))?)?;
            fault();
            if state(&from, &movement.file)? != Some(true)
                || state(&to, &movement.file)? != Some(true)
            {
                return Err(io::Error::other(CHANGED));
            }
            if !movement.copy {
                fs::remove_file(&from)?;
                sync_dir(from.parent().ok_or_else(|| io::Error::other(CHANGED))?)?;
                fault();
            }
            Ok(())
        }
        (Some(true), Some(true)) if movement.copy => Ok(()),
        (Some(true), Some(true)) => {
            fs::remove_file(&from)?;
            sync_dir(from.parent().ok_or_else(|| io::Error::other(CHANGED))?)?;
            fault();
            Ok(())
        }
        (None | Some(false), Some(true)) => Ok(()),
        (None | Some(false), None) if destination_is_discarded => Ok(()),
        _ => Err(io::Error::other(CHANGED)),
    }
}

fn remove_exact(game: &Path, id: &str, stored: &StoredFile, absent_ok: bool) -> io::Result<()> {
    let target = path(game, id, &stored.at)?;
    match state(&target, &stored.file)? {
        None if absent_ok => Ok(()),
        Some(true) => {
            fs::remove_file(&target)?;
            sync_dir(target.parent().ok_or_else(|| io::Error::other(CHANGED))?)?;
            fault();
            Ok(())
        }
        _ => Err(io::Error::other(CHANGED)),
    }
}

fn final_state(game: &Path, intent: &Intent) -> io::Result<()> {
    let mut expected = std::collections::HashMap::<PathBuf, Option<&Identity>>::new();
    for movement in &intent.moves {
        expected.insert(
            path(game, &intent.id, &movement.from)?,
            movement.copy.then_some(&movement.file),
        );
        expected.insert(path(game, &intent.id, &movement.to)?, Some(&movement.file));
    }
    for stored in &intent.discard {
        expected.insert(path(game, &intent.id, &stored.at)?, None);
    }
    if let Commit::Remove { file } = &intent.commit {
        expected.insert(path(game, &intent.id, &file.at)?, None);
    }
    for (path, expected) in expected {
        if let Some(expected) = expected {
            if state(&path, expected)? != Some(true) {
                return Err(io::Error::other(CHANGED));
            }
        } else {
            match path.symlink_metadata() {
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                _ => return Err(io::Error::other(CHANGED)),
            }
        }
    }
    Ok(())
}

fn remove_journal(game: &Path, intent_identity: &Identity) -> io::Result<()> {
    let journal = game.join(INTENT);
    if state(&journal, intent_identity)? != Some(true) {
        return Err(io::Error::other(CHANGED));
    }
    fs::remove_file(&journal)?;
    // Unlink is the commit point. A directory-sync failure must not run rollback
    // after the discoverable intent has gone; a resurrected journal is idempotent.
    let _ = sync_dir(game);
    fault();
    Ok(())
}

fn execute(game: &Path, intent: &Intent, intent_identity: &Identity) -> io::Result<()> {
    validate_intent(game, intent)?;
    prepare_roots(game, intent)?;
    for movement in &intent.moves {
        let destination_is_discarded = intent
            .discard
            .iter()
            .any(|stored| stored.at == movement.to && stored.file == movement.file);
        move_one(game, &intent.id, movement, destination_is_discarded)?;
    }
    for stored in &intent.discard {
        remove_exact(game, &intent.id, stored, true)?;
    }
    match &intent.commit {
        Commit::Keep => {}
        Commit::Remove { file } => remove_exact(game, &intent.id, file, true)?,
    }
    final_state(game, intent)?;
    if intent.remove_backup {
        let backup = game.join(BACKUPS).join(&intent.id);
        if fs::read_dir(&backup)?.next().is_some() {
            return Err(io::Error::other(CHANGED));
        }
        fs::remove_dir(&backup)?;
        sync_dir(&game.join(BACKUPS))?;
        fault();
    }
    remove_journal(game, intent_identity)
}

fn rollback(game: &Path, intent: &Intent, intent_identity: &Identity) -> io::Result<()> {
    for movement in intent.moves.iter().rev() {
        let from = path(game, &intent.id, &movement.from)?;
        let to = path(game, &intent.id, &movement.to)?;
        match (state(&from, &movement.file)?, state(&to, &movement.file)?) {
            (Some(true), None | Some(false)) => {}
            (Some(true), Some(true)) => {
                fs::remove_file(&to)?;
                sync_dir(to.parent().ok_or_else(|| io::Error::other(CHANGED))?)?;
            }
            (None, Some(true)) => {
                fs::hard_link(&to, &from)?;
                sync_dir(from.parent().ok_or_else(|| io::Error::other(CHANGED))?)?;
                if state(&from, &movement.file)? != Some(true)
                    || state(&to, &movement.file)? != Some(true)
                {
                    return Err(io::Error::other(CHANGED));
                }
                fs::remove_file(&to)?;
                sync_dir(to.parent().ok_or_else(|| io::Error::other(CHANGED))?)?;
            }
            _ => return Err(io::Error::other(CHANGED)),
        }
    }
    if let Commit::Remove { file } = &intent.commit
        && state(&path(game, &intent.id, &file.at)?, &file.file)?.is_none()
    {
        return Err(io::Error::other(CHANGED));
    }
    let backup = game.join(BACKUPS).join(&intent.id);
    if backup.try_exists()? && fs::read_dir(&backup)?.next().is_none() {
        fs::remove_dir(&backup)?;
        sync_dir(&game.join(BACKUPS))?;
    }
    remove_journal(game, intent_identity)
}

fn cleanup_started(game: &Path, intent: &Intent) -> io::Result<bool> {
    for stored in &intent.discard {
        if state(&path(game, &intent.id, &stored.at)?, &stored.file)?.is_none() {
            let source = intent
                .moves
                .iter()
                .find(|movement| movement.to == stored.at && movement.file == stored.file)
                .ok_or_else(|| io::Error::other(CHANGED))?;
            if state(&path(game, &intent.id, &source.from)?, &stored.file)? != Some(true) {
                return Ok(true);
            }
        }
    }
    if let Commit::Remove { file } = &intent.commit
        && state(&path(game, &intent.id, &file.at)?, &file.file)?.is_none()
    {
        return Ok(true);
    }
    Ok(false)
}

fn apply_new(game: &Path, intent: &Intent, intent_identity: &Identity) -> io::Result<()> {
    match execute(game, intent, intent_identity) {
        Ok(()) => Ok(()),
        Err(error) if cleanup_started(game, intent)? => {
            Err(io::Error::other(format!("{error}; mod recovery required")))
        }
        Err(error) => match rollback(game, intent, intent_identity) {
            Ok(()) => Err(error),
            Err(recovery) => Err(io::Error::other(format!(
                "{error}; mod recovery required: {recovery}"
            ))),
        },
    }
}

fn preflight(game: &Path, intent: &Intent) -> io::Result<()> {
    validate_intent(game, intent)?;
    let mut vacated = HashSet::new();
    for movement in &intent.moves {
        let from = path(game, &intent.id, &movement.from)?;
        let to = path(game, &intent.id, &movement.to)?;
        if state(&from, &movement.file)? != Some(true) {
            return Err(io::Error::other(CHANGED));
        }
        if !vacated.contains(&to) {
            match to.symlink_metadata() {
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error),
                Ok(_) => return Err(io::Error::new(ErrorKind::AlreadyExists, CHANGED)),
            }
        }
        if !movement.copy {
            vacated.insert(from);
        }
        vacated.remove(&to);
    }
    Ok(())
}

fn write_intent(game: &Path, intent: &Intent) -> io::Result<Identity> {
    validate_intent(game, intent)?;
    let mut seen = HashSet::new();
    for movement in &intent.moves {
        let from = path(game, &intent.id, &movement.from)?;
        let to = path(game, &intent.id, &movement.to)?;
        if from == to || !seen.insert((movement.from.clone(), movement.to.clone())) {
            return Err(io::Error::other(CHANGED));
        }
    }
    // Sync the staged inputs before publishing their recovery recipe. A
    // successful rename transfers ownership to the journal, not the caller.
    sync_dir(&game.join("mods"))?;
    let mut temp = NamedTempFile::new_in(game)?;
    serde_json::to_writer(temp.as_file_mut(), intent)?;
    temp.as_file().sync_all()?;
    let file = identity(temp.path())?;
    if file.len > MAX_RECORD {
        return Err(io::Error::other(CHANGED));
    }
    let journal = game.join(INTENT);
    temp.persist_noclobber(&journal)
        .map_err(|error| error.error)?;
    sync_dir(game).map_err(|error| io::Error::other(format!("{error}; mod recovery required")))?;
    fault();
    Ok(file)
}

fn read_intent(game: &Path) -> io::Result<Option<(Intent, Identity)>> {
    let journal = game.join(INTENT);
    let metadata = match regular(&journal, false) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    if metadata.len() > MAX_RECORD {
        return Err(io::Error::other(CHANGED));
    }
    let journal_identity = identity(&journal)?;
    let intent: Intent = serde_json::from_reader(File::open(&journal)?.take(MAX_RECORD))?;
    validate_intent(game, &intent)?;
    Ok(Some((intent, journal_identity)))
}

pub(crate) fn ensure_settled(game: &Path) -> Result<(), String> {
    match game.join(INTENT).symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.to_string()),
        Ok(_) => Err("Mod recovery is required before this operation.".into()),
    }
}

pub(crate) fn recover_locked(game: &Path) -> Result<(), String> {
    let Some((intent, journal_identity)) = read_intent(game).map_err(|error| error.to_string())?
    else {
        return Ok(());
    };
    execute(game, &intent, &journal_identity).map_err(|error| error.to_string())
}

pub(crate) fn publish(game: &Path, staged: Vec<(NamedTempFile, PathBuf)>) -> Result<(), String> {
    publish_inner(game, staged).map_err(|error| error.to_string())
}

fn publish_inner(game: &Path, staged: Vec<(NamedTempFile, PathBuf)>) -> io::Result<()> {
    if staged.is_empty() || staged.len() > 64 {
        return Err(io::Error::other(CHANGED));
    }
    let id = uuid::Uuid::now_v7().to_string();
    let mut moves = Vec::with_capacity(staged.len() * 2);
    let mut discard = Vec::with_capacity(staged.len());
    for (index, (temp, destination)) in staged.iter().enumerate() {
        let name = destination
            .file_name()
            .and_then(|part| part.to_str())
            .ok_or_else(|| io::Error::other(CHANGED))?;
        check_jar_name(name)?;
        let file = identity(temp.path())?;
        let anchor = format!("anchor-{index}");
        moves.push(Movement {
            from: location(Root::Mods, temp.path(), game, &id)?,
            to: Location {
                root: Root::Backup,
                name: anchor.clone(),
            },
            file: file.clone(),
            copy: true,
        });
        moves.push(Movement {
            from: location(Root::Mods, temp.path(), game, &id)?,
            to: location(Root::Mods, destination, game, &id)?,
            file: file.clone(),
            copy: false,
        });
        discard.push(StoredFile {
            at: Location {
                root: Root::Backup,
                name: anchor,
            },
            file,
        });
    }
    let intent = Intent {
        version: VERSION,
        instance: instance_binding(game)?,
        id,
        moves,
        discard,
        commit: Commit::Keep,
        remove_backup: true,
    };
    preflight(game, &intent)?;
    apply_staged(game, &intent, staged, None)
}

pub(crate) fn rename(game: &Path, from: &Path, to: &Path) -> Result<(), String> {
    rename_inner(game, from, to).map_err(|error| error.to_string())
}

fn rename_inner(game: &Path, from: &Path, to: &Path) -> io::Result<()> {
    let id = uuid::Uuid::now_v7().to_string();
    let file = identity(from)?;
    let anchor = Location {
        root: Root::Backup,
        name: "anchor-0".into(),
    };
    let moves = vec![
        Movement {
            from: location(Root::Mods, from, game, &id)?,
            to: anchor.clone(),
            file: file.clone(),
            copy: true,
        },
        Movement {
            from: location(Root::Mods, from, game, &id)?,
            to: location(Root::Mods, to, game, &id)?,
            file: file.clone(),
            copy: false,
        },
    ];
    let intent = Intent {
        version: VERSION,
        instance: instance_binding(game)?,
        id,
        moves,
        discard: vec![StoredFile { at: anchor, file }],
        commit: Commit::Keep,
        remove_backup: true,
    };
    preflight(game, &intent)?;
    let journal_identity = write_intent(game, &intent)?;
    apply_new(game, &intent, &journal_identity)
}

pub(crate) fn replace(
    game: &Path,
    old: &Path,
    old_sha512: &str,
    staged: Vec<(NamedTempFile, PathBuf)>,
) -> Result<(), String> {
    replace_inner(game, old, old_sha512, staged).map_err(|error| error.to_string())
}

fn replace_inner(
    game: &Path,
    old: &Path,
    old_sha512: &str,
    staged: Vec<(NamedTempFile, PathBuf)>,
) -> io::Result<()> {
    if staged.is_empty() || staged.len() > 64 {
        return Err(io::Error::other(CHANGED));
    }
    let mods = game.join("mods");
    regular(&mods, true)?;
    let old_name = old
        .file_name()
        .and_then(|part| part.to_str())
        .ok_or_else(|| io::Error::other(CHANGED))?;
    check_jar_name(old_name)?;
    if old.parent() != Some(mods.as_path()) {
        return Err(io::Error::other(CHANGED));
    }
    let old_identity = identity(old)?;
    if old_identity.sha512 != old_sha512 {
        return Err(io::Error::other(CHANGED));
    }
    let id = uuid::Uuid::now_v7().to_string();
    let prior_receipt = match game.join(UNDO).symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error),
        Ok(_) => {
            let file = identity(&game.join(UNDO))?;
            Some(file)
        }
    };
    let record = Record {
        backup: id.clone(),
        old: Jar {
            name: old_name.to_owned(),
            hash: old_sha512.to_owned(),
        },
        added: staged
            .iter()
            .map(|(temp, destination)| {
                let name = destination
                    .file_name()
                    .and_then(|part| part.to_str())
                    .ok_or_else(|| io::Error::other(CHANGED))?;
                check_jar_name(name)?;
                Ok(Jar {
                    name: name.to_owned(),
                    hash: identity(temp.path())?.sha512,
                })
            })
            .collect::<io::Result<Vec<_>>>()?,
        previous: prior_receipt.as_ref().map(|file| Jar {
            name: "previous-receipt".into(),
            hash: file.sha512.clone(),
        }),
        identified: true,
    };
    let mut receipt = NamedTempFile::new_in(game)?;
    serde_json::to_writer(receipt.as_file_mut(), &record)?;
    receipt.as_file().sync_all()?;
    let mut moves = Vec::with_capacity(staged.len() + 3);
    if let Some(file) = prior_receipt {
        moves.push(Movement {
            from: Location {
                root: Root::Game,
                name: UNDO.to_owned(),
            },
            to: Location {
                root: Root::Backup,
                name: "previous-receipt".into(),
            },
            file,
            copy: false,
        });
    }
    moves.push(Movement {
        from: location(Root::Mods, old, game, &id)?,
        to: Location {
            root: Root::Backup,
            name: old_name.to_owned(),
        },
        file: old_identity,
        copy: false,
    });
    for (index, (temp, destination)) in staged.iter().enumerate() {
        let file = identity(temp.path())?;
        moves.push(Movement {
            from: location(Root::Mods, temp.path(), game, &id)?,
            to: Location {
                root: Root::Backup,
                name: format!("added-{index}"),
            },
            file: file.clone(),
            copy: true,
        });
        moves.push(Movement {
            from: location(Root::Mods, temp.path(), game, &id)?,
            to: location(Root::Mods, destination, game, &id)?,
            file,
            copy: false,
        });
    }
    moves.push(Movement {
        from: location(Root::Game, receipt.path(), game, &id)?,
        to: Location {
            root: Root::Game,
            name: UNDO.to_owned(),
        },
        file: identity(receipt.path())?,
        copy: false,
    });
    let intent = Intent {
        version: VERSION,
        instance: instance_binding(game)?,
        id,
        moves,
        discard: Vec::new(),
        commit: Commit::Keep,
        remove_backup: false,
    };
    preflight(game, &intent)?;
    apply_staged(game, &intent, staged, Some(receipt))
}

fn apply_staged(
    game: &Path,
    intent: &Intent,
    staged: Vec<(NamedTempFile, PathBuf)>,
    receipt: Option<NamedTempFile>,
) -> io::Result<()> {
    let result = write_intent(game, intent).and_then(|journal| apply_new(game, intent, &journal));
    // After success the temporary names are free for reuse. On failure an
    // unretired journal still owns them. Only a rollback may clean them up.
    if result.is_ok()
        || !matches!(game.join(INTENT).symlink_metadata(), Err(e) if e.kind()==ErrorKind::NotFound)
    {
        for mut file in staged.into_iter().map(|(temp, _)| temp).chain(receipt) {
            file.disable_cleanup(true);
        }
    }
    result
}

pub(crate) fn publish_cloned_undo(
    from: &Path,
    to: &Path,
    expected: Option<&Identity>,
    desired: Option<&Identity>,
) -> Result<(), String> {
    publish_cloned_undo_inner(from, to, expected, desired).map_err(|error| error.to_string())
}

fn publish_cloned_undo_inner(
    from: &Path,
    to: &Path,
    expected: Option<&Identity>,
    desired: Option<&Identity>,
) -> io::Result<()> {
    let current_path = to.join(UNDO);
    let current = match current_path.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => None,
        Err(error) => return Err(error),
        Ok(_) => Some(identity(&current_path)?),
    };
    if matches!((&current, desired), (None, None))
        || matches!((&current, desired), (Some(current), Some(desired)) if current.same_content(desired))
    {
        return Ok(());
    }
    if current.as_ref() != expected {
        return Err(io::Error::other(CHANGED));
    }
    let Some(desired) = desired else {
        fs::remove_file(&current_path)?;
        sync_dir(to)?;
        return Ok(());
    };
    let source_receipt = from.join(UNDO);
    if identity(&source_receipt)? != *desired {
        return Err(io::Error::other(CHANGED));
    }
    let record: Record = serde_json::from_reader(File::open(&source_receipt)?.take(128 * 1024))?;
    if record.added.is_empty()
        || record.added.len() > 64
        || uuid::Uuid::parse_str(&record.backup).is_err()
    {
        return Err(io::Error::other(CHANGED));
    }
    let source_backup = from.join(BACKUPS).join(&record.backup);
    regular(&source_backup, true)?;
    let backups = to.join(BACKUPS);
    fs::create_dir_all(&backups)?;
    let target_backup = backups.join(&record.backup);
    if !target_backup.try_exists()? {
        let temporary = tempfile::Builder::new()
            .prefix("queue-undo-")
            .tempdir_in(&backups)?;
        let candidate = temporary.path().join("backup");
        fs::create_dir(&candidate)?;
        for item in fs::read_dir(&source_backup)? {
            let item = item?;
            let name = item
                .file_name()
                .into_string()
                .map_err(|_| io::Error::other(CHANGED))?;
            check_component(&name)?;
            let source = item.path();
            regular(&source, false)?;
            fs::copy(&source, candidate.join(name))?;
        }
        fs::rename(&candidate, &target_backup)?;
        sync_dir(&backups)?;
    } else {
        regular(&target_backup, true)?;
    }
    for (index, jar) in record.added.iter().enumerate() {
        check_jar_name(&jar.name)?;
        let target_mod = to.join("mods").join(&jar.name);
        let file = identity(&target_mod)?;
        if file.sha512 != jar.hash {
            return Err(io::Error::other(CHANGED));
        }
        if record.identified {
            let anchor = target_backup.join(format!("added-{index}"));
            if anchor.symlink_metadata().is_err() || identity(&anchor)? != file {
                if anchor.try_exists()? {
                    fs::remove_file(&anchor)?;
                }
                fs::hard_link(&target_mod, &anchor)?;
            }
        }
    }
    let mut receipt = NamedTempFile::new_in(to)?;
    io::copy(&mut File::open(&source_receipt)?, receipt.as_file_mut())?;
    receipt.as_file().sync_all()?;
    receipt
        .persist(&current_path)
        .map_err(|error| error.error)?;
    sync_dir(to)
}

pub(crate) fn clone_undo(from: &Path, to: &Path) -> Result<(), String> {
    clone_undo_inner(from, to).map_err(|error| error.to_string())
}

fn clone_undo_inner(from: &Path, to: &Path) -> io::Result<()> {
    let receipt = from.join(UNDO);
    match receipt.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
        Ok(_) => {}
    }
    if regular(&receipt, false)?.len() > 128 * 1024 {
        return Err(io::Error::other(CHANGED));
    }
    let record: Record = serde_json::from_reader(File::open(&receipt)?.take(128 * 1024))?;
    if record.added.is_empty()
        || record.added.len() > 64
        || uuid::Uuid::parse_str(&record.backup).is_err()
    {
        return Err(io::Error::other(CHANGED));
    }
    let source_backup = from.join(BACKUPS).join(&record.backup);
    regular(&from.join(BACKUPS), true)?;
    regular(&source_backup, true)?;
    fs::create_dir_all(to.join(BACKUPS))?;
    let target_backup = to.join(BACKUPS).join(&record.backup);
    fs::create_dir(&target_backup)?;
    for item in fs::read_dir(&source_backup)? {
        let item = item?;
        let name = item
            .file_name()
            .into_string()
            .map_err(|_| io::Error::other(CHANGED))?;
        check_component(&name)?;
        let source = item.path();
        let expected = identity(&source)?;
        let target = target_backup.join(&name);
        fs::copy(&source, &target)?;
        if identity(&source)? != expected || !identity(&target)?.same_content(&expected) {
            return Err(io::Error::other(CHANGED));
        }
    }
    for (index, jar) in record.added.iter().enumerate() {
        check_jar_name(&jar.name)?;
        let source_mod = from.join("mods").join(&jar.name);
        let source_anchor = source_backup.join(format!("added-{index}"));
        if record.identified && identity(&source_mod)? != identity(&source_anchor)? {
            return Err(io::Error::other(CHANGED));
        }
        let target_mod = to.join("mods").join(&jar.name);
        let target_identity = identity(&target_mod)?;
        if target_identity.sha512 != jar.hash {
            return Err(io::Error::other(CHANGED));
        }
        if record.identified {
            let target_anchor = target_backup.join(format!("added-{index}"));
            fs::remove_file(&target_anchor)?;
            fs::hard_link(&target_mod, &target_anchor)?;
        }
    }
    fs::copy(&receipt, to.join(UNDO))?;
    sync_dir(&target_backup)?;
    sync_dir(&to.join(BACKUPS))?;
    sync_dir(to)
}

pub fn available(game: &Path) -> bool {
    regular(&game.join(UNDO), false).is_ok()
}

pub fn undo(game: &Path) -> Result<(), String> {
    undo_inner(game).map_err(|error| error.to_string())
}

fn undo_inner(game: &Path) -> io::Result<()> {
    let receipt = game.join(UNDO);
    if regular(&receipt, false)?.len() > 128 * 1024 {
        return Err(io::Error::other(CHANGED));
    }
    let receipt_identity = identity(&receipt)?;
    let receipt_created = (
        receipt_identity.created_secs,
        receipt_identity.created_nanos,
    );
    let record: Record = serde_json::from_reader(File::open(&receipt)?.take(128 * 1024))?;
    if record.added.is_empty()
        || record.added.len() > 64
        || uuid::Uuid::parse_str(&record.backup).is_err()
    {
        return Err(io::Error::other(CHANGED));
    }
    check_jar_name(&record.old.name)?;
    let id = record.backup.clone();
    let mods = game.join("mods");
    let backup = game.join(BACKUPS).join(&id);
    for directory in [&mods, &game.join(BACKUPS), &backup] {
        regular(directory, true)?;
    }
    let old_path = backup.join(&record.old.name);
    let old_identity = identity(&old_path)?;
    if old_identity.sha512 != record.old.hash {
        return Err(io::Error::other(CHANGED));
    }
    let mut moves = Vec::with_capacity(record.added.len() + 3);
    let mut discard = Vec::with_capacity(record.added.len() * 2 + 1);
    moves.push(Movement {
        from: Location {
            root: Root::Game,
            name: UNDO.to_owned(),
        },
        to: Location {
            root: Root::Backup,
            name: "current-receipt".into(),
        },
        file: receipt_identity.clone(),
        copy: false,
    });
    discard.push(StoredFile {
        at: Location {
            root: Root::Backup,
            name: "current-receipt".into(),
        },
        file: receipt_identity,
    });
    for (index, jar) in record.added.iter().enumerate() {
        check_jar_name(&jar.name)?;
        let source = mods.join(&jar.name);
        let file = identity(&source)?;
        if file.sha512 != jar.hash {
            return Err(io::Error::other(CHANGED));
        }
        if !record.identified && (file.created_secs, file.created_nanos) >= receipt_created {
            // Legacy receipts have no durable inode anchor. Creation order is
            // the only proof that this is the file published before the receipt.
            return Err(io::Error::other(CHANGED));
        }
        if record.identified {
            let anchor = backup.join(format!("added-{index}"));
            let anchor_file = identity(&anchor)?;
            if anchor_file != file {
                return Err(io::Error::other(CHANGED));
            }
            discard.push(StoredFile {
                at: Location {
                    root: Root::Backup,
                    name: format!("added-{index}"),
                },
                file: anchor_file,
            });
        }
        let saved = format!("replaced-{index}");
        moves.push(Movement {
            from: Location {
                root: Root::Mods,
                name: jar.name.clone(),
            },
            to: Location {
                root: Root::Backup,
                name: saved.clone(),
            },
            file: file.clone(),
            copy: false,
        });
        discard.push(StoredFile {
            at: Location {
                root: Root::Backup,
                name: saved,
            },
            file,
        });
    }
    moves.push(Movement {
        from: Location {
            root: Root::Backup,
            name: record.old.name.clone(),
        },
        to: Location {
            root: Root::Mods,
            name: record.old.name,
        },
        file: old_identity,
        copy: false,
    });
    if let Some(previous) = record.previous {
        if previous.name != "previous-receipt" {
            return Err(io::Error::other(CHANGED));
        }
        let previous_path = backup.join(&previous.name);
        let file = identity(&previous_path)?;
        if file.sha512 != previous.hash {
            return Err(io::Error::other(CHANGED));
        }
        moves.push(Movement {
            from: Location {
                root: Root::Backup,
                name: previous.name,
            },
            to: Location {
                root: Root::Game,
                name: UNDO.to_owned(),
            },
            file,
            copy: false,
        });
    }
    let intent = Intent {
        version: VERSION,
        instance: instance_binding(game)?,
        id,
        moves,
        discard,
        commit: Commit::Keep,
        remove_backup: true,
    };
    preflight(game, &intent)?;
    let journal_identity = write_intent(game, &intent)?;
    apply_new(game, &intent, &journal_identity)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn stage(mods: &Path, rows: &[(&str, &str)]) -> Vec<(NamedTempFile, PathBuf)> {
        rows.iter()
            .map(|(name, data)| {
                let mut file = NamedTempFile::new_in(mods).unwrap();
                file.write_all(data.as_bytes()).unwrap();
                file.as_file().sync_all().unwrap();
                (file, mods.join(name))
            })
            .collect()
    }

    #[test]
    fn rollback_on_late_collision_and_undo_only_unchanged_files() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let mods = game.join("mods");
        fs::create_dir(&mods).unwrap();
        let old = mods.join("main.jar");
        let dep = mods.join("dep.jar");
        fs::write(&old, "old").unwrap();
        let old_hash = identity(&old).unwrap().sha512;
        fs::write(&dep, "user").unwrap();
        assert!(
            replace(
                game,
                &old,
                &old_hash,
                stage(&mods, &[("main.jar", "new"), ("dep.jar", "dep")])
            )
            .is_err()
        );
        assert_eq!(fs::read(&old).unwrap(), b"old");
        assert_eq!(fs::read(&dep).unwrap(), b"user");
        assert!(!available(game));
        assert!(!game.join(INTENT).exists());
    }

    #[test]
    fn replacement_and_legacy_receipt_undo_preserve_intervening_identity() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let mods = game.join("mods");
        fs::create_dir(&mods).unwrap();
        let old = mods.join("main.jar");
        fs::write(&old, "old").unwrap();
        let old_hash = identity(&old).unwrap().sha512;
        replace(
            game,
            &old,
            &old_hash,
            stage(&mods, &[("main.jar", "new"), ("dep.jar", "dep")]),
        )
        .unwrap();
        assert!(available(game));
        fs::write(mods.join("dep.jar"), "user").unwrap();
        assert!(undo(game).is_err());
        fs::write(mods.join("dep.jar"), "dep").unwrap();
        undo(game).unwrap();
        assert_eq!(fs::read(&old).unwrap(), b"old");
        assert!(!mods.join("dep.jar").exists());

        let old_hash = identity(&old).unwrap().sha512;
        replace(
            game,
            &old,
            &old_hash,
            stage(&mods, &[("main.jar", "new"), ("dep.jar", "dep")]),
        )
        .unwrap();
        fs::remove_file(mods.join("dep.jar")).unwrap();
        fs::write(mods.join("dep.jar"), "dep").unwrap();
        assert!(undo(game).is_err());
        assert_eq!(fs::read(mods.join("dep.jar")).unwrap(), b"dep");
        fs::remove_file(game.join(INTENT)).unwrap_or(());
        fs::remove_file(game.join(UNDO)).unwrap();
        fs::remove_dir_all(game.join(BACKUPS)).unwrap();
        fs::remove_file(mods.join("main.jar")).unwrap();
        fs::remove_file(mods.join("dep.jar")).unwrap();
        fs::write(&old, "old").unwrap();

        let backup_id = uuid::Uuid::now_v7().to_string();
        let backup = game.join(BACKUPS).join(&backup_id);
        fs::create_dir_all(&backup).unwrap();
        fs::rename(&old, backup.join("main.jar")).unwrap();
        fs::write(&old, "new").unwrap();
        let legacy = Record {
            backup: backup_id,
            old: Jar {
                name: "main.jar".into(),
                hash: identity(&backup.join("main.jar")).unwrap().sha512,
            },
            added: vec![Jar {
                name: "main.jar".into(),
                hash: identity(&old).unwrap().sha512,
            }],
            previous: None,
            identified: false,
        };
        fs::write(game.join(UNDO), serde_json::to_vec(&legacy).unwrap()).unwrap();
        undo(game).unwrap();
        assert_eq!(fs::read(old).unwrap(), b"old");

        legacy_undo(game);
        fs::remove_file(mods.join("new.jar")).unwrap();
        fs::write(mods.join("new.jar"), "new").unwrap();
        assert!(undo(game).is_err());
        assert_eq!(fs::read(mods.join("new.jar")).unwrap(), b"new");
        assert!(available(game));
    }

    #[test]
    fn consecutive_replacements_restore_the_prior_receipt_chain() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path();
        let mods = game.join("mods");
        fs::create_dir(&mods).unwrap();
        let old = mods.join("old.jar");
        fs::write(&old, "old").unwrap();
        replace(
            game,
            &old,
            &identity(&old).unwrap().sha512,
            stage(&mods, &[("middle.jar", "middle")]),
        )
        .unwrap();
        let middle = mods.join("middle.jar");
        replace(
            game,
            &middle,
            &identity(&middle).unwrap().sha512,
            stage(&mods, &[("new.jar", "new")]),
        )
        .unwrap();
        undo(game).unwrap();
        assert_eq!(names(&mods), ["middle.jar"]);
        assert!(available(game));
        undo(game).unwrap();
        assert_eq!(names(&mods), ["old.jar"]);
        assert!(!available(game));
    }

    fn legacy_undo(game: &Path) -> Vec<u8> {
        let mods = game.join("mods");
        let backup_id = uuid::Uuid::now_v7().to_string();
        let backup = game.join(BACKUPS).join(&backup_id);
        fs::create_dir_all(&backup).unwrap();
        fs::write(backup.join("old.jar"), "old").unwrap();
        fs::write(mods.join("new.jar"), "new").unwrap();
        fs::write(mods.join("dep.jar"), "dep").unwrap();
        let record = Record {
            backup: backup_id,
            previous: None,
            identified: false,
            old: Jar {
                name: "old.jar".into(),
                hash: identity(&backup.join("old.jar")).unwrap().sha512,
            },
            added: vec![
                Jar {
                    name: "new.jar".into(),
                    hash: identity(&mods.join("new.jar")).unwrap().sha512,
                },
                Jar {
                    name: "dep.jar".into(),
                    hash: identity(&mods.join("dep.jar")).unwrap().sha512,
                },
            ],
        };
        let bytes = serde_json::to_vec(&record).unwrap();
        fs::write(game.join(UNDO), &bytes).unwrap();
        bytes
    }

    #[test]
    #[ignore]
    fn interruption_child() {
        let Some(game) = std::env::var_os("DIMENSIONS_MOD_CHILD").map(PathBuf::from) else {
            return;
        };
        let mode = std::env::var("DIMENSIONS_MOD_MODE").unwrap();
        let mods = game.join("mods");
        fs::create_dir_all(&mods).unwrap();
        match mode.as_str() {
            "add" => publish(
                &game,
                stage(&mods, &[("new.jar", "new"), ("dep.jar", "dep")]),
            )
            .unwrap(),
            "replace" => {
                let old = mods.join("old.jar");
                fs::write(&old, "old").unwrap();
                let hash = identity(&old).unwrap().sha512;
                replace(
                    &game,
                    &old,
                    &hash,
                    stage(&mods, &[("new.jar", "new"), ("dep.jar", "dep")]),
                )
                .unwrap();
            }
            "undo" => {
                legacy_undo(&game);
                undo(&game).unwrap();
            }
            _ => unreachable!(),
        }
    }

    fn names(mods: &Path) -> Vec<String> {
        let mut names = fs::read_dir(mods)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| !name.starts_with('.'))
            .collect::<Vec<_>>();
        names.sort();
        names
    }

    #[test]
    fn process_interruption_at_every_durable_mutation_recovers_idempotently() {
        let executable = std::env::current_exe().unwrap();
        for (mode, steps, expected) in [
            ("add", 13, vec!["dep.jar", "new.jar"]),
            ("replace", 14, vec!["dep.jar", "new.jar"]),
            ("undo", 14, vec!["old.jar"]),
        ] {
            for step in 1..=steps {
                let root = tempfile::tempdir().unwrap();
                let game = root.path().join("game");
                let status = std::process::Command::new(&executable)
                    .args(["--exact", "swap::tests::interruption_child", "--ignored"])
                    .env("DIMENSIONS_MOD_CHILD", &game)
                    .env("DIMENSIONS_MOD_MODE", mode)
                    .env("DIMENSIONS_MOD_ABORT_AT", step.to_string())
                    .status()
                    .unwrap();
                assert_eq!(
                    status.code(),
                    Some(197),
                    "{mode} step {step} did not hit the fault"
                );
                recover_locked(&game).unwrap();
                recover_locked(&game).unwrap();
                let mods = game.join("mods");
                assert_eq!(names(&mods), expected, "{mode} step {step}");
                match mode {
                    "add" | "replace" => {
                        assert_eq!(fs::read(mods.join("new.jar")).unwrap(), b"new");
                        assert_eq!(fs::read(mods.join("dep.jar")).unwrap(), b"dep");
                    }
                    "undo" => assert_eq!(fs::read(mods.join("old.jar")).unwrap(), b"old"),
                    _ => unreachable!(),
                }
                assert!(!game.join(INTENT).exists());
                assert_eq!(available(&game), mode == "replace");
            }
        }
    }

    #[test]
    fn recovery_blocks_new_receipts_before_publish_and_after_unlink() {
        let executable = std::env::current_exe().unwrap();

        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("replace");
        let status = std::process::Command::new(&executable)
            .args(["--exact", "swap::tests::interruption_child", "--ignored"])
            .env("DIMENSIONS_MOD_CHILD", &game)
            .env("DIMENSIONS_MOD_MODE", "replace")
            .env("DIMENSIONS_MOD_ABORT_AT", "4")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(197));
        let receipt_temp = fs::read_dir(&game)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .find(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(".tmp"))
                    && fs::read(path)
                        .is_ok_and(|bytes| serde_json::from_slice::<Record>(&bytes).is_ok())
            })
            .unwrap();
        fs::copy(&receipt_temp, game.join(UNDO)).unwrap();
        assert!(recover_locked(&game).is_err());
        assert!(game.join(UNDO).exists());
        assert!(game.join(INTENT).exists());

        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("undo");
        let status = std::process::Command::new(&executable)
            .args(["--exact", "swap::tests::interruption_child", "--ignored"])
            .env("DIMENSIONS_MOD_CHILD", &game)
            .env("DIMENSIONS_MOD_MODE", "undo")
            .env("DIMENSIONS_MOD_ABORT_AT", "10")
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(197));
        let backup = fs::read_dir(game.join(BACKUPS))
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let stale = Record {
            backup: backup.file_name().unwrap().to_str().unwrap().into(),
            old: Jar {
                name: "old.jar".into(),
                hash: identity(&game.join("mods/old.jar")).unwrap().sha512,
            },
            added: vec![
                Jar {
                    name: "new.jar".into(),
                    hash: identity(&backup.join("replaced-0")).unwrap().sha512,
                },
                Jar {
                    name: "dep.jar".into(),
                    hash: identity(&backup.join("replaced-1")).unwrap().sha512,
                },
            ],
            previous: None,
            identified: false,
        };
        fs::write(game.join(UNDO), serde_json::to_vec(&stale).unwrap()).unwrap();
        assert!(recover_locked(&game).is_err());
        assert!(game.join(UNDO).exists());
        assert!(game.join(INTENT).exists());
        assert_eq!(names(&game.join("mods")), ["old.jar"]);
    }

    #[test]
    fn recovery_never_removes_a_later_identical_file() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let mods = game.join("mods");
        fs::create_dir(&mods).unwrap();
        let staged = stage(&mods, &[("one.jar", "same")]);
        let id = uuid::Uuid::now_v7().to_string();
        let movement = Movement {
            from: location(Root::Mods, staged[0].0.path(), game, &id).unwrap(),
            to: Location {
                root: Root::Mods,
                name: "one.jar".into(),
            },
            file: identity(staged[0].0.path()).unwrap(),
            copy: false,
        };
        let intent = Intent {
            version: VERSION,
            instance: instance_binding(game).unwrap(),
            id,
            moves: vec![movement],
            discard: vec![],
            commit: Commit::Keep,
            remove_backup: false,
        };
        let journal_identity = write_intent(game, &intent).unwrap();
        fs::write(mods.join("one.jar"), "same").unwrap();
        assert!(execute(game, &intent, &journal_identity).is_err());
        assert_eq!(fs::read(mods.join("one.jar")).unwrap(), b"same");
        assert!(game.join(INTENT).exists());
    }
}
