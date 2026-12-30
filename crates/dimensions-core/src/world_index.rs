//! Native saves only. Callers hold the shared storage guard across each operation.
use crate::{
    library::{self, Instance},
    migration, preferences, world_trust, worlds,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashSet},
    fs::File,
    io::{self, BufWriter, ErrorKind, Read, Write},
    path::Path,
};
use tempfile::NamedTempFile;

mod play;
pub(crate) mod scan;
pub use play::{WorldTarget, copy_to, resolve};
use scan::{Level, Stamp};

/// Locate a physical save without authorizing launch or mutation.
pub(crate) fn locate(root: &Path, row: &Instance, id: &str) -> Result<String, String> {
    play::locate(root, row, id)
}

/// Resolve a launch folder only when its current physical and environment
/// evidence remains admitted.
pub(crate) fn for_launch(root: &Path, row: &Instance, id: &str) -> Result<String, String> {
    let folder = locate(root, row, id)?;
    let game = scan::games(root)?.join(&row.id);
    let environment = world_trust::environment(&game, row)?;
    let world = game.join("saves").join(&folder);
    if !world_trust::permitted(root, &world, &environment)? {
        return Err("This world is not admitted for the selected environment".into());
    }
    Ok(folder)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub instance_id: String,
    pub folder: String,
    pub name: String,
    pub modified: i64,
    pub independent: bool,
    pub default_instance: Option<String>,
    pub last_instance: Option<String>,
    pub icon: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    id: String,
    instance_id: String,
    folder: String,
    level: Level,
    configured: bool,
    independent: bool,
    default_instance: Option<String>,
    last_instance: Option<String>,
    // Never trust a path from the index for access to the filesystem.
    #[serde(skip)]
    icon: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Index {
    version: u32,
    worlds: Vec<Record>,
}

const INDEX: &str = "world-index.json";
const LIMIT: u64 = 32 * 1024 * 1024;
type Records = BTreeMap<String, Record>;

fn valid_instance(id: &str) -> bool {
    id.len() == 36 && uuid::Uuid::try_parse(id).is_ok()
}

fn load(root: &Path) -> io::Result<Records> {
    let path = root.join(INDEX);
    let mut records = Records::new();
    match worlds::metadata(&path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(records),
        Ok(meta) if meta.is_file() && meta.len() <= LIMIT => (),
        Ok(_) => return Err(io::Error::other("Invalid world index file")),
        Err(e) => return Err(e),
    }
    let mut bytes = Vec::new();
    worlds::open_file(&path, false)?
        .take(LIMIT + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > LIMIT {
        return Err(io::Error::other("World index too large"));
    }
    let index: Index = serde_json::from_slice(&bytes)?;
    if index.version != 1 {
        return Err(io::Error::other("Unsupported world index version"));
    }
    for record in index.worlds {
        let mut parts = record.id.split('-');
        if ![16, 16, 32].into_iter().all(|width| {
            parts.next().is_some_and(|part| {
                !part.is_empty()
                    && part.len() <= width
                    && part.bytes().all(|b| b.is_ascii_hexdigit())
            })
        }) || parts.next().is_some()
            || !valid_instance(&record.instance_id)
            || !worlds::valid_folder(&record.folder)
            || !record
                .default_instance
                .as_deref()
                .is_none_or(valid_instance)
            || !record.last_instance.as_deref().is_none_or(valid_instance)
            || records.insert(record.id.clone(), record).is_some()
        {
            return Err(io::Error::other("Invalid world index entry"));
        }
    }
    Ok(records)
}

fn lock(root: &Path) -> io::Result<File> {
    let path = root.join(".world-index.lock");
    let file = match File::create_new(&path) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            if !worlds::metadata(&path)?.is_file() {
                return Err(io::Error::other("Invalid world index lock"));
            }
            worlds::open_file(&path, true)?
        }
        result => result?,
    };
    file.lock()?;
    Ok(file)
}

/// Discover current saves without creating storage, recovering a move or publishing an index.
pub fn list(root: &Path, rows: &[Instance]) -> Result<Vec<Entry>, String> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }
    let games = scan::games(root)?;
    let saved = load(root).map_err(|e| e.to_string())?;
    let active: HashSet<_> = rows
        .iter()
        .filter(|r| !r.archived && !r.legacy_player)
        .map(|r| r.id.as_str())
        .collect();
    let mut entries: Vec<_> = scan::discover(&games, rows, &saved)
        .records
        .into_iter()
        .map(|world| {
            let available = |id: &String| {
                active.contains(id.as_str()) && (world.independent || id == &world.instance_id)
            };
            Entry {
                id: world.id,
                name: world.level.name.unwrap_or_else(|| world.folder.clone()),
                modified: world.level.stamp.seconds(),
                independent: world.independent,
                default_instance: world.default_instance.filter(available),
                last_instance: world.last_instance.filter(available),
                instance_id: world.instance_id,
                folder: world.folder,
                icon: world.icon,
            }
        })
        .collect();
    entries.sort_unstable_by(|a, b| {
        b.modified
            .cmp(&a.modified)
            .then_with(|| a.instance_id.cmp(&b.instance_id))
            .then_with(|| a.folder.cmp(&b.folder))
    });
    Ok(entries)
}

/// Publish the supplied sources, e.g. just the instance that exited. Unavailable
/// and omitted sources retain their settings but never supply rows to list().
pub fn refresh(root: &Path, rows: &[Instance]) -> Result<(), String> {
    if rows.is_empty() {
        return Ok(());
    }
    update(root, rows, None)
}

pub fn configure(
    root: &Path,
    id: &str,
    independent: bool,
    default_instance: Option<String>,
) -> Result<(), String> {
    edit(
        root,
        id,
        Change::Configure {
            independent,
            default_instance,
        },
    )
}

/// Call after exit only with positive evidence of entry, not merely a JVM launch.
pub fn record_opened(root: &Path, id: &str, instance_id: &str) -> Result<(), String> {
    edit(
        root,
        id,
        Change::Opened {
            instance_id,
            key: None,
        },
    )
}

pub(crate) fn record_opened_if_latest(
    root: &Path,
    id: &str,
    instance_id: &str,
    key: &library::settlement::Key,
) -> Result<(), String> {
    edit(
        root,
        id,
        Change::Opened {
            instance_id,
            key: Some(key),
        },
    )
}

enum Change<'a> {
    Configure {
        independent: bool,
        default_instance: Option<String>,
    },
    Opened {
        instance_id: &'a str,
        key: Option<&'a library::settlement::Key>,
    },
}

fn edit(root: &Path, id: &str, change: Change<'_>) -> Result<(), String> {
    let mut rows = library::list(&root.join("instances"))?;
    rows.retain(|row| !row.archived && matches!(migration::legacy_player(root, row), Ok(false)));
    update(root, &rows, Some((id, change)))
}

fn update(root: &Path, rows: &[Instance], edit: Option<(&str, Change<'_>)>) -> Result<(), String> {
    let games = scan::games(root)?;
    let _lock = lock(root).map_err(|e| e.to_string())?;
    if let Some((id, Change::Opened { key: Some(key), .. })) = &edit
        && !library::settlement::target_is_latest(
            &root.join("instances"),
            &library::PlayedTarget::World((*id).to_owned()),
            key,
        )?
    {
        return Ok(());
    }
    let mut saved = load(root).map_err(|e| e.to_string())?;
    let scan::Discovery {
        mut records,
        mut complete,
    } = scan::discover(&games, rows, &saved);
    let mut guard_ids = HashSet::new();
    if let Some((id, change)) = edit {
        records.retain(|r| r.id == id);
        let Some(world) = records.first_mut() else {
            return if matches!(&change, Change::Opened { key: Some(_), .. }) {
                Ok(())
            } else {
                Err("World is no longer available".into())
            };
        };
        let target = match change {
            Change::Configure {
                independent,
                default_instance,
            } => {
                world.configured = true;
                world.independent = independent;
                if !independent && world.last_instance.as_ref() != Some(&world.instance_id) {
                    world.last_instance = None;
                }
                world.default_instance = default_instance;
                world.default_instance.as_deref()
            }
            Change::Opened { instance_id, .. } => {
                world.last_instance = Some(instance_id.to_owned());
                Some(instance_id)
            }
        };
        if let Some(target) = target {
            if (!world.independent && target != world.instance_id)
                || !rows.iter().any(|r| r.id == target)
            {
                return Err("Select an available instance for this world".into());
            }
            guard_ids.insert(target.to_owned());
        }
        complete.clear();
    }
    guard_ids.extend(records.iter().map(|r| r.instance_id.clone()));
    guard_ids.extend(complete.iter().cloned());
    let guards = guard_ids
        .iter()
        .map(|id| migration::GameGuard::existing(root, &games, id))
        .collect::<Result<Vec<_>, _>>()?;
    saved.retain(|_, world| !complete.contains(&world.instance_id));
    publish(root, &games, saved, records, &guards).map_err(|e| e.to_string())
}

fn session_stamp(path: &Path) -> io::Result<Option<Stamp>> {
    match Stamp::read(path, false) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        result => result.map(Some),
    }
}

fn publish(
    root: &Path,
    games: &Path,
    mut saved: Records,
    records: Vec<Record>,
    guards: &[migration::GameGuard],
) -> io::Result<()> {
    let mut sessions = Vec::with_capacity(records.len());
    for world in &records {
        let path = games
            .join(&world.instance_id)
            .join("saves")
            .join(&world.folder);
        if !preferences::checked_metadata(&path)?.is_dir() || scan::world_id(&path)? != world.id {
            return Err(io::Error::other("World changed during indexing"));
        }
        let lock = path.join("session.lock");
        let stamp = session_stamp(&lock)?;
        sessions.push((path, stamp, worlds::lock_session(&lock)?));
        saved.remove(&world.id);
    }
    let mut worlds = records;
    worlds.extend(saved.into_values());
    let index = Index { version: 1, worlds };
    let mut staged = NamedTempFile::new_in(root)?;
    {
        let mut out = BufWriter::new(&mut staged);
        serde_json::to_writer(&mut out, &index)?;
        out.flush()?;
    }
    if staged.as_file().metadata()?.len() > LIMIT {
        return Err(io::Error::other("World index too large"));
    }
    staged.as_file().sync_all()?;
    for guard in guards {
        guard.verify()?;
    }
    for (world, (path, stamp, _)) in index.worlds.iter().zip(&sessions) {
        if !preferences::checked_metadata(path)?.is_dir()
            || scan::world_id(path)? != world.id
            || session_stamp(&path.join("session.lock"))? != *stamp
            || Stamp::read(&path.join("level.dat"), false)? != world.level.stamp
        {
            return Err(io::Error::other("World changed during indexing"));
        }
    }
    staged.persist(root.join(INDEX))?;
    Ok(())
}

#[cfg(test)]
mod tests;
