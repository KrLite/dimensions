use super::directory;
#[cfg(unix)]
use crate::process_stamp;
use crate::{library, migration, preferences};
use serde::{Deserialize, Serialize};
#[cfg(unix)]
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::{
    fs::{self, File, TryLockError},
    io::{Read, Write},
    path::{Path, PathBuf},
    time::UNIX_EPOCH,
};

const VERSION: u8 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SessionOwnership {
    Owned,
    Unconfirmed,
    Ended,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SessionSettlement {
    #[default]
    Pending,
    Settled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionProbe {
    pub id: String,
    pub attempt: Option<String>,
    pub pid: Option<u32>,
    pub started: Option<i64>,
    pub demo: Option<bool>,
    pub ownership: SessionOwnership,
    pub settlement: SessionSettlement,
    pub error: Option<String>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Record {
    #[serde(default)]
    version: u8,
    #[serde(default)]
    attempt: String,
    #[serde(default)]
    attempted_at: u64,
    pid: u32,
    started: u64,
    demo: bool,
    device: u64,
    inode: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    log_name: Option<String>,
    #[cfg(windows)]
    lease: usize,
    #[serde(default)]
    promote: bool,
    #[serde(default)]
    settlement: SessionSettlement,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    completed_at: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    target: Option<library::PlayedTarget>,
    #[serde(default)]
    history_committed: bool,
}

impl Record {
    fn supported(&self) -> bool {
        self.pid != 0
            && self.started != 0
            && match self.version {
                0 => self.attempt.is_empty(),
                VERSION => {
                    uuid::Uuid::try_parse(&self.attempt).is_ok_and(|id| id.get_version_num() == 7)
                        && self.attempted_at > 0
                }
                _ => false,
            }
    }

    fn attempt(&self) -> String {
        if self.version == VERSION && !self.attempt.is_empty() {
            self.attempt.clone()
        } else {
            format!(
                "legacy-{}-{}-{:x}-{:x}",
                self.pid, self.started, self.device, self.inode
            )
        }
    }
}

pub(super) struct Registration {
    path: PathBuf,
    identity: (u64, u64),
    attempt: String,
    _file: File,
}

impl Registration {
    #[cfg(all(unix, test))]
    pub(super) fn attempt(&self) -> &str {
        &self.attempt
    }

    pub(super) fn abort(self) {
        if file_id(&self.path) == Some(self.identity) {
            let _ = fs::remove_file(&self.path);
        }
    }
}

#[cfg(unix)]
fn file_id(path: &Path) -> Option<(u64, u64)> {
    let meta = path.symlink_metadata().ok()?;
    meta.is_file().then(|| (meta.dev(), meta.ino()))
}
#[cfg(windows)]
use super::windows::log_id as file_id;

fn write_record(path: &Path, record: &Record) -> Result<File, String> {
    let dir = path.parent().ok_or("Invalid session path")?;
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(super::message)?;
    file.write_all(&serde_json::to_vec(record).map_err(|e| e.to_string())?)
        .map_err(super::message)?;
    file.as_file().sync_all().map_err(super::message)?;
    file.persist(path).map_err(|e| e.to_string())
}

pub(super) struct Attempt<'a> {
    pub id: &'a str,
    pub attempt: &'a str,
    pub attempted_at: u64,
    pub demo: bool,
    pub promote: bool,
    pub log: &'a Path,
}

pub(super) fn register(
    root: &Path,
    run: Attempt<'_>,
    pid: u32,
    #[cfg(windows)] identity: (u64, usize),
) -> Result<Registration, String> {
    let Attempt {
        id,
        attempt,
        attempted_at,
        demo,
        promote,
        log,
    } = run;
    if uuid::Uuid::try_parse(attempt).is_err() {
        return Err("Invalid session attempt".into());
    }
    let dir = directory(root, "sessions")?;
    let path = dir.join(format!("{id}.json"));
    if path.exists() {
        return Err("A previous session still needs settlement".into());
    }
    let (device, inode) = file_id(log).ok_or("Could not identify session log")?;
    let record = Record {
        version: VERSION,
        attempt: attempt.to_owned(),
        attempted_at,
        pid,
        #[cfg(unix)]
        started: process_stamp::start(pid).ok_or("Could not identify Java process")?,
        #[cfg(windows)]
        started: identity.0,
        #[cfg(windows)]
        lease: identity.1,
        demo,
        device,
        inode,
        log_name: log
            .file_name()
            .and_then(|name| name.to_str())
            .map(str::to_owned),
        promote,
        settlement: SessionSettlement::Pending,
        completed_at: None,
        target: None,
        history_committed: false,
    };
    let file = write_record(&path, &record)?;
    let identity = file_id(&path).ok_or("Could not identify session registration")?;
    Ok(Registration {
        path,
        identity,
        attempt: attempt.to_owned(),
        _file: file,
    })
}

pub(super) struct Finish {
    pub outcome: Option<(library::settlement::Key, library::PlayedTarget)>,
    registration: Option<Registration>,
}

impl Finish {
    pub(super) fn retire(mut self) -> Result<(), String> {
        if let Some(registration) = self.registration.take() {
            retire(&registration.path, &registration.attempt)?;
        }
        Ok(())
    }
}

fn retire(path: &Path, attempt: &str) -> Result<(), String> {
    let Some(mut record) = read(path) else {
        return if path.try_exists().map_err(super::message)? {
            Err("Invalid session registration".into())
        } else {
            Ok(())
        };
    };
    if !record.supported() || record.attempt() != attempt {
        return Err("Session attempt changed before retirement".into());
    }
    record.settlement = SessionSettlement::Settled;
    let file = write_record(path, &record)?;
    drop(file);
    fs::remove_file(path).map_err(super::message)
}

pub(super) fn finish(
    root: &Path,
    game: &Path,
    id: &str,
    registration: Registration,
    promote: bool,
    target: Option<library::PlayedTarget>,
) -> Result<Finish, String> {
    let mut record = read(&registration.path).ok_or("Invalid session registration")?;
    if !record.supported() || record.attempt() != registration.attempt {
        return Err("Session attempt changed before settlement".into());
    }
    let (log, candidate_log) =
        record_log(game, &record).ok_or("Session log identity changed before settlement")?;
    record.promote &= promote;
    record.target = record.promote.then_some(target).flatten();
    if record.completed_at.is_none() {
        record.completed_at = Some(completion_time(&log)?);
    }
    let file = write_record(&registration.path, &record)?;
    drop(file);
    let outcome = settle_record(
        root,
        game,
        id,
        &registration.path,
        &log,
        candidate_log,
        &mut record,
    )?;
    let keep = outcome.is_some().then_some(registration);
    Ok(Finish {
        outcome,
        registration: keep,
    })
}

fn open(path: &Path) -> Option<File> {
    let mut options = File::options();
    #[cfg(unix)]
    options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(
        &mut options,
        windows_sys::Win32::Storage::FileSystem::FILE_FLAG_OPEN_REPARSE_POINT,
    );
    options.read(true).open(path).ok()
}

fn read(path: &Path) -> Option<Record> {
    let file = open(path)?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > 4096 {
        return None;
    }
    serde_json::from_reader(file.take(4096)).ok()
}

#[derive(Deserialize)]
struct Header {
    #[serde(default)]
    version: u64,
    #[serde(default)]
    attempt: Option<String>,
}

fn unsupported_header(path: &Path) -> Option<Option<String>> {
    let file = open(path)?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > 4096 {
        return None;
    }
    let header: Header = serde_json::from_reader(file.take(4096)).ok()?;
    (header.version > u64::from(VERSION)).then_some(header.attempt)
}

fn unknown(id: &str, attempt: Option<String>) -> SessionProbe {
    SessionProbe {
        id: id.to_owned(),
        attempt,
        pid: None,
        started: None,
        demo: None,
        ownership: SessionOwnership::Unconfirmed,
        settlement: SessionSettlement::Pending,
        error: None,
    }
}

struct Inspection {
    probe: SessionProbe,
    path: PathBuf,
    log: PathBuf,
    candidate_log: bool,
    _lock: Option<File>,
}

fn record_log(game: &Path, record: &Record) -> Option<(PathBuf, bool)> {
    let launcher = game.join("launcher.log");
    if file_id(&launcher) == Some((record.device, record.inode)) {
        return Some((launcher, false));
    }
    let attempt = record.attempt();
    let name = record.log_name.as_deref()?;
    if Path::new(name).file_name().and_then(|part| part.to_str()) != Some(name)
        || !name.starts_with(&format!(".launcher-{attempt}-"))
        || !name.ends_with(".log")
    {
        return None;
    }
    let candidate = game.join(name);
    (file_id(&candidate) == Some((record.device, record.inode))).then_some((candidate, true))
}

pub(super) fn settle_before_launch(root: &Path, id: &str, game: &Path) -> Result<(), String> {
    let path = root.join("sessions").join(format!("{id}.json"));
    if !path.try_exists().map_err(super::message)? {
        return Ok(());
    }
    let mut record = read(&path).ok_or("Previous session registration is unreadable")?;
    if !record.supported() {
        return Err("Previous session registration has an unsupported version".into());
    }
    if record.settlement == SessionSettlement::Settled {
        fs::remove_file(path).map_err(super::message)?;
        return Ok(());
    }
    let (log, candidate) =
        record_log(game, &record).ok_or("Previous session identity is unconfirmed")?;
    let outcome = settle_record(root, game, id, &path, &log, candidate, &mut record)?;
    if outcome.is_some() {
        return Err("Previous session world settlement is pending".into());
    }
    Ok(())
}

fn inspect(game: &Path, id: &str, path: &Path) -> Inspection {
    let launcher_log = game.join("launcher.log");
    let lock = open(&game.join("runtime.lock"));
    let lock_valid = lock
        .as_ref()
        .is_some_and(|file| file.metadata().is_ok_and(|meta| meta.is_file()));
    let ended = if lock_valid {
        match lock.as_ref().unwrap().try_lock() {
            Ok(()) => {
                #[cfg(windows)]
                {
                    super::windows::busy(game).ok() == Some(false)
                }
                #[cfg(unix)]
                {
                    true
                }
            }
            Err(TryLockError::WouldBlock) => false,
            Err(_) => {
                return Inspection {
                    probe: unknown(id, unsupported_header(path).flatten()),
                    path: path.to_owned(),
                    log: launcher_log.clone(),
                    candidate_log: false,
                    _lock: lock,
                };
            }
        }
    } else {
        return Inspection {
            probe: unknown(id, unsupported_header(path).flatten()),
            path: path.to_owned(),
            log: launcher_log.clone(),
            candidate_log: false,
            _lock: lock,
        };
    };
    // An ended attempt is read only after acquiring the instance lock. A new
    // launch therefore cannot replace this record between classification and settlement.
    let Some(record) = read(path) else {
        return Inspection {
            probe: unknown(id, unsupported_header(path).flatten()),
            path: path.to_owned(),
            log: launcher_log.clone(),
            candidate_log: false,
            _lock: lock,
        };
    };
    if !record.supported() {
        return Inspection {
            probe: unknown(id, (!record.attempt.is_empty()).then_some(record.attempt)),
            path: path.to_owned(),
            log: launcher_log.clone(),
            candidate_log: false,
            _lock: lock,
        };
    }
    let attempt = record.attempt();
    let identified_log = record_log(game, &record);
    let (log, candidate_log) = identified_log
        .clone()
        .unwrap_or_else(|| (launcher_log.clone(), false));
    let log_matches = identified_log.is_some();
    let ownership = if ended && (log_matches || record.settlement == SessionSettlement::Settled) {
        SessionOwnership::Ended
    } else if !ended && log_matches {
        #[cfg(windows)]
        let owned = super::windows::owns(game, record.pid, record.started, record.lease);
        #[cfg(unix)]
        let owned = process_stamp::owns_log(record.pid, &log)
            && process_stamp::start(record.pid) == Some(record.started);
        if owned {
            SessionOwnership::Owned
        } else {
            SessionOwnership::Unconfirmed
        }
    } else {
        SessionOwnership::Unconfirmed
    };
    let probe = SessionProbe {
        id: id.to_owned(),
        attempt: Some(attempt),
        pid: Some(record.pid),
        started: i64::try_from(record.started).ok(),
        demo: Some(record.demo),
        ownership,
        settlement: record.settlement,
        error: None,
    };
    Inspection {
        probe,
        path: path.to_owned(),
        log,
        candidate_log,
        _lock: lock,
    }
}

pub(super) fn projected_attempt(root: &Path, id: &str, game: &Path) -> Result<String, String> {
    let path = root.join("sessions").join(format!("{id}.json"));
    let inspection = inspect(game, id, &path);
    if inspection.probe.ownership != SessionOwnership::Owned {
        return Err("The active session cannot be identified".into());
    }
    let attempt = inspection.probe.attempt.ok_or("Missing game attempt")?;
    super::projection::bound(game, &attempt)?;
    Ok(attempt)
}

fn completion_time(log: &Path) -> Result<u64, String> {
    log.metadata()
        .map_err(super::message)?
        .modified()
        .map_err(super::message)?
        .duration_since(UNIX_EPOCH)
        .map_err(|e| e.to_string())
        .map(|time| time.as_millis() as u64)
}

fn settle_record(
    root: &Path,
    game: &Path,
    id: &str,
    path: &Path,
    log: &Path,
    candidate_log: bool,
    record: &mut Record,
) -> Result<Option<(library::settlement::Key, library::PlayedTarget)>, String> {
    if record.settlement == SessionSettlement::Settled {
        fs::remove_file(path).map_err(super::message)?;
        return Ok(None);
    }
    if record.completed_at.is_none() {
        record.completed_at = Some(completion_time(log)?);
        let file = write_record(path, record)?;
        drop(file);
    }
    let key = library::settlement::Key {
        completed_at: record.completed_at.unwrap(),
        attempt: record.attempt(),
    };
    let eligible =
        (record.version == 0 || record.promote) && !record.demo && super::successful_log(log)?;
    if super::projection::active(game)? {
        let settled = super::projection::reclaim(root, game, &record.attempt(), eligible)?;
        record.target = if eligible {
            settled.target.clone()
        } else {
            None
        };
        drop(write_record(path, record)?);
        settled.retire()?;
    }
    let outcome = if eligible {
        let row = library::lookup(&root.join("instances"), id)?;
        if !row.archived && !migration::legacy_player(root, &row)? {
            library::settlement::record(
                &root.join("instances"),
                id,
                key.clone(),
                record.target.clone(),
            )?;
            record.history_committed = true;
            match record.target.clone() {
                Some(target @ library::PlayedTarget::World(_)) => Some((key, target)),
                _ => None,
            }
        } else {
            None
        }
    } else {
        None
    };
    if candidate_log {
        fs::rename(log, game.join("launcher.log")).map_err(super::message)?;
    }
    if outcome.is_some() {
        let file = write_record(path, record)?;
        drop(file);
    } else {
        record.settlement = SessionSettlement::Settled;
        let file = write_record(path, record)?;
        drop(file);
        fs::remove_file(path).map_err(super::message)?;
    }
    Ok(outcome)
}

fn settle(root: &Path, game: &Path, mut inspection: Inspection) -> Result<SessionProbe, String> {
    if inspection.probe.ownership != SessionOwnership::Ended {
        return Ok(inspection.probe);
    }
    let expected = inspection
        .probe
        .attempt
        .clone()
        .ok_or("Invalid session registration")?;
    let mut record = read(&inspection.path).ok_or("Invalid session registration")?;
    if !record.supported() || record.attempt() != expected {
        return Err("Session attempt changed before settlement".into());
    }
    let outcome = settle_record(
        root,
        game,
        &inspection.probe.id,
        &inspection.path,
        &inspection.log,
        inspection.candidate_log,
        &mut record,
    )?;
    if let Some((key, library::PlayedTarget::World(world))) = outcome {
        drop(inspection._lock.take());
        crate::world_index::record_opened_if_latest(root, &world, &inspection.probe.id, &key)?;
        let guard = open(&game.join("runtime.lock")).ok_or("Invalid instance lock")?;
        guard
            .try_lock()
            .map_err(|_| "Instance became active during settlement".to_string())?;
        #[cfg(windows)]
        if super::windows::busy(game).map_err(super::message)? {
            return Err("Instance became active during settlement".into());
        }
        retire(&inspection.path, &expected)?;
        drop(guard);
    }
    inspection.probe.settlement = SessionSettlement::Settled;
    Ok(inspection.probe)
}

fn entries(root: &Path) -> Result<Vec<(String, PathBuf)>, String> {
    let dir = root.join("sessions");
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for entry in fs::read_dir(dir).map_err(super::message)? {
        let path = entry.map_err(super::message)?.path();
        let Some(id) = path
            .file_name()
            .and_then(|n| n.to_str())
            .and_then(|n| n.strip_suffix(".json"))
        else {
            continue;
        };
        if id.len() == 36 && uuid::Uuid::try_parse(id).is_ok() {
            entries.push((id.to_owned(), path));
        }
    }
    entries.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(entries)
}

fn unregistered_busy(game: &Path) -> bool {
    let path = game.join("runtime.lock");
    let Some(lock) = open(&path) else {
        return !matches!(path.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound);
    };
    if !lock.metadata().is_ok_and(|meta| meta.is_file()) {
        return true;
    }
    match lock.try_lock() {
        Err(TryLockError::WouldBlock) => true,
        Err(_) => true,
        Ok(()) => {
            #[cfg(windows)]
            {
                super::windows::busy(game).ok() != Some(false)
            }
            #[cfg(unix)]
            {
                false
            }
        }
    }
}

fn legacy(root: &Path, id: &str) -> bool {
    library::lookup(&root.join("instances"), id)
        .is_ok_and(|row| migration::legacy_player(root, &row).unwrap_or(true))
}

pub fn session_probes(root: &Path) -> Result<Vec<SessionProbe>, String> {
    let games = preferences::games_path_read_only(root).map_err(super::message)?;
    let registered = entries(root)?;
    let registered_ids = registered
        .iter()
        .map(|(id, _)| id.clone())
        .collect::<std::collections::HashSet<_>>();
    let mut probes = Vec::new();
    for (id, path) in registered {
        let game = games.join(&id);
        if legacy(root, &id) {
            if unregistered_busy(&game) {
                probes.push(unknown(&id, None));
            }
            continue;
        }
        let inspection = inspect(&game, &id, &path);
        let mut fallback = inspection.probe.clone();
        match settle(root, &game, inspection) {
            Ok(probe) => probes.push(probe),
            Err(_) => {
                fallback.error = Some("Session settlement failed".into());
                probes.push(fallback);
            }
        }
    }
    if games.symlink_metadata().is_ok_and(|meta| meta.is_dir()) {
        for entry in fs::read_dir(&games).map_err(super::message)? {
            let entry = entry.map_err(super::message)?;
            let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
                continue;
            };
            if id.len() == 36
                && uuid::Uuid::try_parse(&id).is_ok()
                && !registered_ids.contains(id.as_str())
                && entry.file_type().is_ok_and(|kind| kind.is_dir())
                && (unregistered_busy(&entry.path())
                    || super::projection::active(&entry.path()).unwrap_or(true))
            {
                probes.push(unknown(&id, None));
            }
        }
    }
    probes.sort_by(|a, b| a.id.cmp(&b.id).then_with(|| a.attempt.cmp(&b.attempt)));
    Ok(probes)
}

fn bare_lock_state(game: &Path) -> SessionOwnership {
    if super::projection::active(game).unwrap_or(true) {
        return SessionOwnership::Unconfirmed;
    }
    let Some(lock) = open(&game.join("runtime.lock")) else {
        return SessionOwnership::Unconfirmed;
    };
    if !lock.metadata().is_ok_and(|m| m.is_file()) {
        return SessionOwnership::Unconfirmed;
    }
    match lock.try_lock() {
        Ok(()) => {
            #[cfg(windows)]
            if super::windows::busy(game).ok() != Some(false) {
                return SessionOwnership::Unconfirmed;
            }
            SessionOwnership::Ended
        }
        Err(_) => SessionOwnership::Unconfirmed,
    }
}

pub fn probe_unregistered(root: &Path, id: &str) -> Result<SessionProbe, String> {
    if id.len() != 36 || uuid::Uuid::try_parse(id).is_err() {
        return Err("Invalid session identity".into());
    }
    let games = preferences::games_path_read_only(root).map_err(super::message)?;
    let ownership = bare_lock_state(&games.join(id));
    Ok(SessionProbe {
        id: id.to_owned(),
        attempt: None,
        pid: None,
        started: None,
        demo: None,
        ownership,
        settlement: if ownership == SessionOwnership::Ended {
            SessionSettlement::Settled
        } else {
            SessionSettlement::Pending
        },
        error: None,
    })
}

pub fn probe_attempt(root: &Path, id: &str, attempt: &str) -> Result<SessionProbe, String> {
    if id.len() != 36
        || uuid::Uuid::try_parse(id).is_err()
        || attempt.is_empty()
        || attempt.len() > 160
        || attempt.contains(char::is_control)
    {
        return Err("Invalid session identity".into());
    }
    let game = preferences::games_path_read_only(root)
        .map_err(super::message)?
        .join(id);
    if legacy(root, id) {
        return Ok(unknown(id, None));
    }
    let path = root.join("sessions").join(format!("{id}.json"));
    if path.try_exists().map_err(super::message)? {
        let current = inspect(&game, id, &path);
        if current.probe.attempt.as_deref() == Some(attempt) {
            let mut fallback = current.probe.clone();
            return match settle(root, &game, current) {
                Ok(probe) => Ok(probe),
                Err(_) => {
                    fallback.error = Some("Session settlement failed".into());
                    Ok(fallback)
                }
            };
        }
        if matches!(
            current.probe.ownership,
            SessionOwnership::Owned | SessionOwnership::Ended
        ) && current.probe.attempt.is_some()
        {
            return Ok(SessionProbe {
                id: id.to_owned(),
                attempt: Some(attempt.to_owned()),
                pid: None,
                started: None,
                demo: None,
                ownership: SessionOwnership::Ended,
                settlement: SessionSettlement::Settled,
                error: None,
            });
        }
        return Ok(unknown(id, Some(attempt.to_owned())));
    }
    let ownership = bare_lock_state(&game);
    Ok(SessionProbe {
        id: id.to_owned(),
        attempt: Some(attempt.to_owned()),
        pid: None,
        started: None,
        demo: None,
        ownership,
        settlement: if ownership == SessionOwnership::Ended {
            SessionSettlement::Settled
        } else {
            SessionSettlement::Pending
        },
        error: None,
    })
}

#[cfg(all(unix, test))]
mod tests {
    use super::*;
    use std::process::{Child, Command, Stdio};

    fn launch(root: &Path, game: &Path, lock: &File) -> Child {
        let log = tempfile::NamedTempFile::new_in(game)
            .unwrap()
            .persist(game.join("launcher.log"))
            .unwrap();
        let mut cmd = Command::new("/bin/cat");
        cmd.stdin(Stdio::piped())
            .stdout(log.try_clone().unwrap())
            .stderr(log);
        super::super::spawn_locked(&mut cmd, root, lock).unwrap()
    }

    fn register_child(
        root: &Path,
        game: &Path,
        id: &str,
        child: &Child,
        demo: bool,
    ) -> Registration {
        let attempt = uuid::Uuid::now_v7().to_string();
        register(
            root,
            Attempt {
                id,
                attempt: &attempt,
                attempted_at: 1,
                demo,
                promote: !demo,
                log: &game.join("launcher.log"),
            },
            child.id(),
        )
        .unwrap()
    }

    #[test]
    fn staged_disable_uses_one_trial_on_the_first_continue_after_exit() {
        if !super::super::in_lock_test_child() {
            return;
        }
        use crate::{mod_queue, runtime, world_index, world_trust};
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let row = library::create(
            &root.join("instances"),
            "Game".into(),
            "1.20.1".into(),
            library::Loader::Vanilla,
        )
        .unwrap();
        let game = runtime::game_dir(root, &row.id).unwrap();
        let original = game.join("saves/Old");
        fs::create_dir_all(&original).unwrap();
        fs::write(original.join("level.dat"), b"preserve").unwrap();
        fs::create_dir(game.join("mods")).unwrap();
        fs::write(game.join("mods/content.jar"), b"content").unwrap();
        let world = world_index::scan::world_id(&original).unwrap();
        world_trust::admit(
            root,
            &original,
            &world_trust::environment(&game, &row).unwrap(),
        )
        .unwrap();
        let lock = runtime::instance_lock(root, &row.id).unwrap();
        let mut child = launch(root, &game, &lock);
        let registration = register_child(root, &game, &row.id, &child, false);
        let run = runtime::projection::prepare(root, &game, &row, registration.attempt()).unwrap();
        let view = run.view.clone();
        let leases = run.arm().unwrap();
        assert_eq!(
            runtime::mod_attempt(root, &row.id).unwrap().as_deref(),
            Some(registration.attempt())
        );
        assert!(runtime::import_mod(root, &row.id, None, &game.join("mods/content.jar")).is_err());
        runtime::edit_mods(root, &row.id, |staged| {
            fs::rename(
                staged.join("mods/content.jar"),
                staged.join("mods/content.jar.disabled"),
            )
            .map_err(super::super::message)
        })
        .unwrap();
        assert!(game.join("mods/content.jar").is_file() && view.join("mods/content.jar").is_file());
        fs::write(
            view.join(".dimensions-temp/quick-play.json"),
            br#"[{"type":"singleplayer","id":"Old","lastPlayedTime":"now","gamemode":"survival"}]"#,
        )
        .unwrap();
        child.stdin.take().unwrap().write_all(b"[Render thread/INFO]: Created: minecraft:textures/atlas/gui.png-atlas\n[Render thread/INFO]: Stopping!\n").unwrap();
        child.wait().unwrap();
        drop((leases, registration, lock));
        assert_eq!(
            session_probes(root).unwrap()[0].settlement,
            SessionSettlement::Settled
        );
        assert_eq!(
            crate::continue_target::select(root)
                .unwrap()
                .unwrap()
                .destination,
            crate::continue_target::Destination::World {
                world_id: world.clone()
            }
        );
        let target = world_index::resolve(root, &world, None).unwrap();
        let proof = target.trial.unwrap();
        let trial = world_index::copy_to(root, &world, &row.id, &proof).unwrap();
        let retry = world_index::copy_to(root, &world, &row.id, &proof).unwrap();
        assert_eq!(trial.world_id, retry.world_id);
        assert!(
            world_index::resolve(root, &trial.world_id, None)
                .unwrap()
                .direct
        );
        let _guard = runtime::instance_lock(root, &row.id).unwrap();
        let changes = mod_queue::preview(&game).unwrap().unwrap();
        mod_queue::apply_locked(&game, &changes.fingerprint).unwrap();
        let next =
            runtime::projection::prepare(root, &game, &row, &uuid::Uuid::now_v7().to_string())
                .unwrap();
        assert!(next.view.join("saves").join(&trial.folder).is_dir());
        assert!(!next.view.join("saves/Old").exists());
        assert_eq!(fs::read(original.join("level.dat")).unwrap(), b"preserve");
        assert_eq!(fs::read_dir(game.join("saves")).unwrap().count(), 2);
    }

    #[test]
    fn normal_exit_retires_before_reconnect_and_immediate_relaunch() {
        if !super::super::in_lock_test_child() {
            return;
        }
        use super::super::{Session, game_dir, instance, instance_lock, quick_play};
        use crate::library::{self, Loader, PlayedTarget};

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let id = library::create(
            &root.join("instances"),
            "Game".into(),
            "1.20.1".into(),
            Loader::Vanilla,
        )
        .unwrap()
        .id;
        let game = game_dir(root, &id).unwrap();
        let lock = instance_lock(root, &id).unwrap();
        let mut child = launch(root, &game, &lock);
        let registration = register_child(root, &game, &id, &child, false);
        let first_attempt = registration.attempt().to_owned();
        let session = Session {
            registration,
            instance: lock,
            worlds: Vec::new(),
            game: game.clone(),
        };
        assert_eq!(session_probes(root).unwrap()[0].pid, Some(child.id()));
        let clean_exit = concat!(
            "[Render thread/INFO]: Created: minecraft:textures/atlas/gui.png-atlas\n",
            "[Render thread/INFO]: Stopping!\n"
        );
        let stdin = child.stdin.as_mut().unwrap();
        stdin.write_all(clean_exit.as_bytes()).unwrap();
        assert!(child.wait().unwrap().success());
        let [exiting] = session_probes(root).unwrap().try_into().unwrap();
        assert_eq!(exiting.ownership, super::SessionOwnership::Unconfirmed);
        assert!(root.join("sessions").join(format!("{id}.json")).exists());
        assert!(instance_lock(root, &id).is_err());
        assert_eq!(instance(root, &id).unwrap().last_played, 0);

        let target = || PlayedTarget::Server {
            id: "server".into(),
            address: "localhost".into(),
        };
        quick_play::settle(root, &id, Some(target()), session, true).unwrap();
        assert!(!root.join("sessions").join(format!("{id}.json")).exists());
        assert!(session_probes(root).unwrap().is_empty());
        assert_eq!(instance(root, &id).unwrap().last_target, Some(target()));

        let lock = instance_lock(root, &id).unwrap();
        let mut child = launch(root, &game, &lock);
        let next = register_child(root, &game, &id, &child, false);
        let old = probe_attempt(root, &id, &first_attempt).unwrap();
        assert_eq!(
            (old.ownership, old.settlement),
            (
                super::SessionOwnership::Ended,
                super::SessionSettlement::Settled
            )
        );
        let [current] = session_probes(root).unwrap().try_into().unwrap();
        assert_eq!(current.attempt.as_deref(), Some(next.attempt()));
        assert_eq!(current.ownership, super::SessionOwnership::Owned);
        assert_eq!(session_probes(root).unwrap()[0].pid, Some(child.id()));
        assert!(child.wait().unwrap().success());
        next.abort();
        assert!(!root.join("sessions").join(format!("{id}.json")).exists());
    }

    #[test]
    fn unpublished_log_keeps_previous_log_until_registration_and_recovers_afterward() {
        if !super::super::in_lock_test_child() {
            return;
        }
        use crate::library::{self, Loader};

        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let id = library::create(
            &root.join("instances"),
            "Game".into(),
            "1.20.1".into(),
            Loader::Vanilla,
        )
        .unwrap()
        .id;
        let game = super::super::game_dir(root, &id).unwrap();
        let launcher = game.join("launcher.log");
        fs::write(&launcher, b"previous").unwrap();
        let attempt = uuid::Uuid::now_v7().to_string();
        let lock = super::super::instance_lock(root, &id).unwrap();

        let failed = super::super::AttemptLog::new(&game, &attempt).unwrap();
        fs::write(failed.path(), b"failed handoff").unwrap();
        let output = failed.output().unwrap();
        let mut failed_command = Command::new("/bin/cat");
        failed_command
            .stdin(Stdio::piped())
            .stdout(output.try_clone().unwrap())
            .stderr(output);
        let mut failed_child =
            super::super::world_lease::spawn(failed_command, root, &lock, &[]).unwrap();
        let sessions = super::super::directory(root, "sessions").unwrap();
        let occupied = sessions.join(format!("{id}.json"));
        fs::write(&occupied, b"busy").unwrap();
        assert!(
            register(
                root,
                Attempt {
                    id: &id,
                    attempt: &attempt,
                    attempted_at: 1,
                    demo: true,
                    promote: false,
                    log: failed.path()
                },
                failed_child.id()
            )
            .is_err()
        );
        failed_child.kill().unwrap();
        failed_child.wait().unwrap();
        fs::remove_file(occupied).unwrap();
        drop(failed);
        assert_eq!(fs::read(&launcher).unwrap(), b"previous");

        let candidate = super::super::AttemptLog::new(&game, &attempt).unwrap();
        let candidate_path = candidate.path().to_owned();
        let output = candidate.output().unwrap();
        let mut command = Command::new("/bin/cat");
        command
            .stdin(Stdio::piped())
            .stdout(output.try_clone().unwrap())
            .stderr(output);
        let mut child = super::super::world_lease::spawn(command, root, &lock, &[]).unwrap();
        let _registration = register(
            root,
            Attempt {
                id: &id,
                attempt: &attempt,
                attempted_at: 1,
                demo: true,
                promote: false,
                log: &candidate_path,
            },
            child.id(),
        )
        .unwrap();
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(b"attempt log")
            .unwrap();
        child.wait().unwrap();
        let kept = candidate.keep().unwrap();
        assert_eq!(kept, candidate_path);
        drop(lock);

        let [ended] = session_probes(root).unwrap().try_into().unwrap();
        assert_eq!(
            (ended.ownership, ended.settlement),
            (
                super::SessionOwnership::Ended,
                super::SessionSettlement::Settled
            )
        );
        assert_eq!(fs::read(&launcher).unwrap(), b"attempt log");
        assert!(!candidate_path.exists());
    }

    #[test]
    fn corrupt_registration_with_busy_lock_is_unconfirmed_without_fabricated_identity() {
        if !super::super::in_lock_test_child() {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let id = uuid::Uuid::now_v7().to_string();
        let game = super::super::game_dir(root, &id).unwrap();
        let _lock = super::super::lock(&game).unwrap();
        let dir = super::super::directory(root, "sessions").unwrap();
        fs::write(dir.join(format!("{id}.json")), b"{").unwrap();

        let [probe] = session_probes(root).unwrap().try_into().unwrap();
        assert_eq!(probe.id, id);
        assert_eq!(probe.ownership, super::SessionOwnership::Unconfirmed);
        assert_eq!(probe.settlement, super::SessionSettlement::Pending);
        assert_eq!(
            (probe.attempt, probe.pid, probe.started, probe.demo),
            (None, None, None, None)
        );
        fs::remove_file(dir.join(format!("{id}.json"))).unwrap();
        let [unregistered] = session_probes(root).unwrap().try_into().unwrap();
        assert_eq!(unregistered.ownership, super::SessionOwnership::Unconfirmed);
        assert_eq!((unregistered.attempt, unregistered.pid), (None, None));
        let tracked = uuid::Uuid::now_v7().to_string();
        let missing = probe_attempt(root, &id, &tracked).unwrap();
        assert_eq!(missing.ownership, super::SessionOwnership::Unconfirmed);
        assert_eq!(
            (missing.pid, missing.started, missing.demo),
            (None, None, None)
        );
        assert_eq!(
            probe_unregistered(root, &id).unwrap().ownership,
            super::SessionOwnership::Unconfirmed
        );
        drop(_lock);
        let ended = probe_unregistered(root, &id).unwrap();
        assert_eq!(ended.ownership, super::SessionOwnership::Ended);
        assert_eq!(ended.attempt, None);
        let absent = uuid::Uuid::now_v7().to_string();
        assert_eq!(
            probe_unregistered(root, &absent).unwrap().ownership,
            super::SessionOwnership::Unconfirmed
        );
    }

    #[test]
    fn legacy_probe_remains_stable_across_windows_and_missing_attempts_fail_closed() {
        if !super::super::in_lock_test_child() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = uuid::Uuid::now_v7().to_string();
        let game = super::super::game_dir(root, &id).unwrap();
        let lock = super::super::lock(&game).unwrap();
        let mut child = launch(root, &game, &lock);
        let registration = register_child(root, &game, &id, &child, true);
        let mut legacy = read(&registration.path).unwrap();
        legacy.attempt.clear();
        drop(write_record(&registration.path, &legacy).unwrap());
        let unsupported = session_probes(root).unwrap().remove(0);
        assert_eq!(unsupported.ownership, SessionOwnership::Unconfirmed);
        assert_eq!(unsupported.pid, None);
        legacy.version = 0;
        drop(write_record(&registration.path, &legacy).unwrap());
        let a = session_probes(root).unwrap().remove(0);
        let b = session_probes(root).unwrap().remove(0);
        assert_eq!(a.ownership, SessionOwnership::Owned);
        let key = a.attempt.unwrap();
        assert_eq!(b.attempt.as_deref(), Some(key.as_str()));
        child.wait().unwrap();
        drop(lock);
        for _ in 0..2 {
            let ended = probe_attempt(root, &id, &key).unwrap();
            assert_eq!(
                (ended.ownership, ended.settlement),
                (SessionOwnership::Ended, SessionSettlement::Settled)
            );
        }
    }

    #[test]
    fn unknown_registration_version_is_never_treated_as_exit() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let id = uuid::Uuid::now_v7().to_string();
        let game = super::super::game_dir(root, &id).unwrap();
        let _lock = super::super::lock(&game).unwrap();
        let dir = super::super::directory(root, "sessions").unwrap();
        fs::write(
            dir.join(format!("{id}.json")),
            serde_json::json!({"version": 99, "attempt": "future"}).to_string(),
        )
        .unwrap();

        let probe = probe_attempt(root, &id, "future").unwrap();
        assert_eq!(probe.ownership, super::SessionOwnership::Unconfirmed);
        assert_eq!(probe.settlement, super::SessionSettlement::Pending);
        assert_eq!(probe.attempt.as_deref(), Some("future"));
        assert_eq!((probe.pid, probe.started, probe.demo), (None, None, None));
    }

    #[test]
    fn replaced_log_before_exit_never_promotes_history() {
        if !super::super::in_lock_test_child() {
            return;
        }
        use crate::library::{self, Loader};

        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let row = library::create(
            &root.join("instances"),
            "Game".into(),
            "1.20.1".into(),
            Loader::Vanilla,
        )
        .unwrap();
        let game = super::super::game_dir(root, &row.id).unwrap();
        let lock = super::super::instance_lock(root, &row.id).unwrap();
        let mut child = launch(root, &game, &lock);
        let registration = register_child(root, &game, &row.id, &child, false);
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(
                concat!(
                    "[Render thread/INFO]: Created: minecraft:textures/atlas/gui.png-atlas\n",
                    "[Render thread/INFO]: Stopping!\n"
                )
                .as_bytes(),
            )
            .unwrap();
        fs::rename(game.join("launcher.log"), game.join("replaced.log")).unwrap();
        fs::write(game.join("launcher.log"), b"unrelated").unwrap();
        child.wait().unwrap();
        drop(lock);

        let [probe] = session_probes(root).unwrap().try_into().unwrap();
        assert_eq!(probe.ownership, super::SessionOwnership::Unconfirmed);
        assert_eq!(
            super::super::instance(root, &row.id).unwrap().last_played,
            0
        );
        registration.abort();
    }

    #[test]
    fn legacy_registration_stays_read_only_and_never_controls_a_running_game() {
        if !super::super::in_lock_test_child() {
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let row = library::create(
            &root.join("instances"),
            "Legacy".into(),
            "1.20.1".into(),
            library::Loader::Vanilla,
        )
        .unwrap();
        let game = super::super::game_dir(root, &row.id).unwrap();
        let lock = super::super::instance_lock(root, &row.id).unwrap();
        let mut child = launch(root, &game, &lock);
        let registration = register_child(root, &game, &row.id, &child, false);
        let path = registration.path.clone();
        let before = fs::read(&path).unwrap();
        let marker = root.join("development").join(format!("{}.json", row.id));
        fs::create_dir(marker.parent().unwrap()).unwrap();
        fs::write(&marker, b"{broken").unwrap();
        drop(lock);
        let probe = session_probes(root).unwrap().pop().unwrap();
        assert_eq!(probe.ownership, SessionOwnership::Unconfirmed);
        assert!(probe.pid.is_none());
        assert!(child.try_wait().unwrap().is_none());
        assert!(super::super::instance_lock(root, &row.id).is_err());
        child.stdin.take().unwrap().write_all(b"[Render thread/INFO]: Created: minecraft:textures/atlas/gui.png-atlas\n[Render thread/INFO]: Stopping!\n").unwrap();
        child.wait().unwrap();
        for _ in 0..2 {
            assert!(session_probes(root).unwrap().is_empty());
        }
        assert_eq!(fs::read(path).unwrap(), before);
        assert_eq!(fs::read(marker).unwrap(), b"{broken");
        assert_eq!(
            library::lookup(&root.join("instances"), &row.id)
                .unwrap()
                .last_played,
            0
        );
        assert!(crate::continue_target::select(root).unwrap().is_none());
    }

    #[test]
    fn four_clients_keep_distinct_attempt_and_process_identity() {
        if !super::super::in_lock_test_child() {
            return;
        }
        use crate::library::{self, Loader};

        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let mut clients = Vec::new();
        for slot in 0..4 {
            let id = library::create(
                &root.join("instances"),
                format!("Client {slot}"),
                "1.20.1".into(),
                Loader::Vanilla,
            )
            .unwrap()
            .id;
            let game = super::super::game_dir(root, &id).unwrap();
            let lock = super::super::instance_lock(root, &id).unwrap();
            let child = launch(root, &game, &lock);
            let registration = register_child(root, &game, &id, &child, true);
            clients.push((id, lock, child, registration));
        }
        let probes = session_probes(root).unwrap();
        assert_eq!(probes.len(), 4);
        let attempts = probes
            .iter()
            .map(|probe| probe.attempt.as_deref().unwrap())
            .collect::<std::collections::HashSet<_>>();
        let pids = probes
            .iter()
            .map(|probe| probe.pid.unwrap())
            .collect::<std::collections::HashSet<_>>();
        assert_eq!((attempts.len(), pids.len()), (4, 4));
        assert!(
            probes
                .iter()
                .all(|probe| probe.ownership == super::SessionOwnership::Owned)
        );
        for (_, lock, mut child, registration) in clients {
            child.wait().unwrap();
            registration.abort();
            drop(lock);
        }
    }

    #[test]
    fn detached_child_requires_unchanged_identity_log_and_lock() {
        if !super::super::in_lock_test_child() {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let id = uuid::Uuid::now_v7().to_string();
        let game = super::super::game_dir(root, &id).unwrap();
        let lock = super::super::lock(&game).unwrap();
        let log = game.join("launcher.log");
        let mut child = launch(root, &game, &lock);
        let registration = register_child(root, &game, &id, &child, true);
        drop(lock);
        let path = registration.path.clone();
        let original = fs::read(&path).unwrap();
        let mut changed = read(&path).unwrap();
        changed.started += 1;
        fs::write(&path, serde_json::to_vec(&changed).unwrap()).unwrap();
        assert_eq!(
            session_probes(root).unwrap()[0].ownership,
            super::SessionOwnership::Unconfirmed
        );
        let probe = probe_attempt(root, &id, &changed.attempt).unwrap();
        assert_eq!(probe.ownership, super::SessionOwnership::Unconfirmed);
        assert_eq!(probe.pid, Some(child.id()));
        fs::write(&path, b"invalid").unwrap();
        assert_eq!(
            session_probes(root).unwrap()[0].ownership,
            super::SessionOwnership::Unconfirmed
        );
        fs::write(&path, original).unwrap();
        let found = session_probes(root).unwrap();
        assert_eq!(found[0].pid, Some(child.id()));
        assert_eq!(found[0].ownership, super::SessionOwnership::Owned);
        assert_eq!(found[0].demo, Some(true));
        fs::rename(&log, game.join("old")).unwrap();
        fs::write(&log, b"other").unwrap();
        assert_eq!(
            session_probes(root).unwrap()[0].ownership,
            super::SessionOwnership::Unconfirmed
        );
        child.wait().unwrap();
        assert_eq!(
            session_probes(root).unwrap()[0].ownership,
            super::SessionOwnership::Unconfirmed
        );
        assert!(root.join("sessions").join(format!("{id}.json")).exists());
        registration.abort();
    }

    #[test]
    fn vanished_confirmed_world_does_not_leave_attempt_pending() {
        if !super::super::in_lock_test_child() {
            return;
        }
        use crate::library::{self, Loader};

        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let row = library::create(
            &root.join("instances"),
            "Game".into(),
            "1.20.1".into(),
            Loader::Vanilla,
        )
        .unwrap();
        let game = super::super::game_dir(root, &row.id).unwrap();
        let save = game.join("saves/Vanishing");
        fs::create_dir_all(&save).unwrap();
        fs::write(save.join("level.dat"), b"test").unwrap();
        let world = crate::world_index::list(root, std::slice::from_ref(&row))
            .unwrap()
            .pop()
            .unwrap();
        let lock = super::super::instance_lock(root, &row.id).unwrap();
        let mut child = launch(root, &game, &lock);
        let registration = register_child(root, &game, &row.id, &child, false);
        let mut stored = read(&registration.path).unwrap();
        stored.target = Some(library::PlayedTarget::World(world.id));
        drop(write_record(&registration.path, &stored).unwrap());
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(
                concat!(
                    "[Render thread/INFO]: Created: minecraft:textures/atlas/gui.png-atlas\n",
                    "[Render thread/INFO]: Stopping!\n"
                )
                .as_bytes(),
            )
            .unwrap();
        child.wait().unwrap();
        drop((registration, lock));
        fs::remove_dir_all(save).unwrap();

        let [settled] = session_probes(root).unwrap().try_into().unwrap();
        assert_eq!(
            (settled.ownership, settled.settlement),
            (
                super::SessionOwnership::Ended,
                super::SessionSettlement::Settled
            )
        );
        assert!(settled.error.is_none());
        assert!(
            !root
                .join("sessions")
                .join(format!("{}.json", row.id))
                .exists()
        );
        assert!(super::super::instance(root, &row.id).unwrap().last_played > 0);
    }

    #[test]
    fn failed_history_settlement_keeps_attempt_for_safe_retry() {
        if !super::super::in_lock_test_child() {
            return;
        }
        use crate::library::{self, Loader};

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let row = library::create(
            &root.join("instances"),
            "Game".into(),
            "1.20.1".into(),
            Loader::Vanilla,
        )
        .unwrap();
        let game = super::super::game_dir(root, &row.id).unwrap();
        let save = game.join("saves/Recovered");
        fs::create_dir_all(&save).unwrap();
        fs::write(save.join("level.dat"), b"test").unwrap();
        let world = crate::world_index::list(root, std::slice::from_ref(&row))
            .unwrap()
            .pop()
            .unwrap();
        let lock = super::super::instance_lock(root, &row.id).unwrap();
        let mut child = launch(root, &game, &lock);
        let registration = register_child(root, &game, &row.id, &child, false);
        let attempt = registration.attempt().to_owned();
        let mut stored = read(&registration.path).unwrap();
        stored.target = Some(library::PlayedTarget::World(world.id.clone()));
        let updated = write_record(&registration.path, &stored).unwrap();
        drop(updated);
        child
            .stdin
            .as_mut()
            .unwrap()
            .write_all(
                concat!(
                    "[Render thread/INFO]: Created: minecraft:textures/atlas/gui.png-atlas\n",
                    "[Render thread/INFO]: Stopping!\n"
                )
                .as_bytes(),
            )
            .unwrap();
        child.wait().unwrap();
        drop((registration, lock));

        let record = root.join("instances").join(format!("{}.json", row.id));
        let saved = fs::read(&record).unwrap();
        fs::write(&record, b"{").unwrap();
        let [pending] = session_probes(root).unwrap().try_into().unwrap();
        assert_eq!(pending.error.as_deref(), Some("Session settlement failed"));
        let registration: Record =
            read(&root.join("sessions").join(format!("{}.json", row.id))).unwrap();
        let completed_at = registration.completed_at.unwrap();
        fs::write(
            game.join("launcher.log"),
            concat!(
                "[Render thread/INFO]: Created: minecraft:textures/atlas/gui.png-atlas\n",
                "[Render thread/INFO]: Stopping!\n",
                "later diagnostic\n"
            ),
        )
        .unwrap();
        let pending = probe_attempt(root, &row.id, &attempt).unwrap();
        assert_eq!(pending.ownership, super::SessionOwnership::Ended);
        assert_eq!(pending.settlement, super::SessionSettlement::Pending);

        fs::write(record, saved).unwrap();
        let [settled] = session_probes(root).unwrap().try_into().unwrap();
        assert!(session_probes(root).unwrap().is_empty());
        assert_eq!(settled.ownership, super::SessionOwnership::Ended);
        assert_eq!(settled.settlement, super::SessionSettlement::Settled);
        assert_eq!(
            super::super::instance(root, &row.id).unwrap().last_played,
            completed_at
        );
        assert_eq!(
            crate::world_index::list(root, std::slice::from_ref(&row)).unwrap()[0]
                .last_instance
                .as_deref(),
            Some(row.id.as_str())
        );
        let repeated = probe_attempt(root, &row.id, &attempt).unwrap();
        assert_eq!(
            (repeated.ownership, repeated.settlement),
            (settled.ownership, settled.settlement)
        );
        assert_eq!(
            (repeated.pid, repeated.started, repeated.demo),
            (None, None, None)
        );
    }
}
