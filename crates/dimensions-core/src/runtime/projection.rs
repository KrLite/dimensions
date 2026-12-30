//! The registered process is released only after its isolated view is recoverable.
use super::{message, quick_play, world_lease};
use crate::{
    library::{Instance, PlayedTarget},
    run_config,
    world_index::scan::world_id,
    world_trust,
    worlds::{
        self,
        projection::{self, Status},
    },
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read},
    path::{Path, PathBuf},
};

#[cfg(test)]
mod tests;

const ACTIVE: &str = ".dimensions-active-run.json";
const INVALID: &str = "Cannot verify the pending game session";
const TEMP: &str = ".dimensions-temp";

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    version: u8,
    attempt: String,
    game_id: String,
    view_id: String,
    environment: String,
    allowed: Vec<String>,
}

pub(crate) struct Prepared {
    game: PathBuf,
    parent: tempfile::TempDir,
    pub view: PathBuf,
    pub temp: PathBuf,
    pub leases: Vec<File>,
    intent: Intent,
}

pub fn ensure_settled(game: &Path) -> Result<(), String> {
    match worlds::metadata(&game.join(ACTIVE)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(message(e)),
        Ok(_) => Err("Finish recovering the previous game session first".into()),
    }
}

fn existing_dir(path: &Path) -> Result<bool, String> {
    match worlds::metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(message(e)),
        Ok(m) if m.is_dir() => Ok(true),
        _ => Err(INVALID.into()),
    }
}

fn candidates(game: &Path) -> Result<Vec<PathBuf>, String> {
    let saves = game.join("saves");
    let mut paths = Vec::new();
    if existing_dir(&saves)? {
        for entry in fs::read_dir(&saves).map_err(message)? {
            let entry = entry.map_err(message)?;
            if !entry.file_type().map_err(message)?.is_dir()
                || !entry.file_name().to_str().is_some_and(worlds::valid_folder)
            {
                continue;
            }
            let path = entry.path();
            if worlds::metadata(&path).is_ok_and(|m| m.is_dir())
                && worlds::metadata(&path.join("level.dat")).is_ok_and(|m| m.is_file())
            {
                paths.push(path);
            }
        }
    }
    Ok(paths)
}

fn allowed(root: &Path, game: &Path, env: &str) -> Result<Vec<String>, String> {
    let paths = candidates(game)?;
    let permissions = world_trust::permitted_many(
        root,
        &paths.iter().map(PathBuf::as_path).collect::<Vec<_>>(),
        env,
    )?;
    Ok(paths
        .iter()
        .zip(permissions)
        .filter(|(_, yes)| *yes)
        .map(|(p, _)| p.file_name().unwrap().to_str().unwrap().to_owned())
        .collect())
}

fn leases(game: &Path, folders: &[String], recovering: bool) -> Result<Vec<File>, String> {
    let mut leases = Vec::with_capacity(folders.len());
    let saves = game.join("saves");
    if !existing_dir(&saves)? && recovering {
        return Ok(leases);
    }
    for folder in folders {
        if !worlds::valid_folder(folder) {
            return Err(INVALID.into());
        }
        let path = saves.join(folder);
        if recovering && !existing_dir(&path)? {
            continue;
        }
        leases.push(if recovering {
            world_lease::write(&path).map_err(message)?
        } else {
            world_lease::reserve(&path)
                .map_err(message)?
                .ok_or(INVALID)?
        });
    }
    Ok(leases)
}

pub(crate) fn prepare(
    root: &Path,
    game: &Path,
    row: &Instance,
    attempt: &str,
) -> Result<Prepared, String> {
    ensure_settled(game)?;
    let game = game.canonicalize().map_err(message)?;
    let attempts = super::directory(&game, run_config::RUN_ROOT)?;
    let parent = tempfile::Builder::new()
        .prefix(attempt)
        .rand_bytes(0)
        .tempdir_in(attempts)
        .map_err(message)?;
    let view = parent.path().join(run_config::RUN_GAME);
    run_config::prepare(&game, &view)?;
    let environment = world_trust::environment(&view, row)?;
    if environment != world_trust::environment(&game, row)? {
        return Err("The enabled game content changed during launch".into());
    }
    let allowed = allowed(root, &game, &environment)?;
    let leases = leases(&game, &allowed, false)?;
    fs::create_dir(view.join("saves")).map_err(message)?;
    projection::prepare(&game, &view, &allowed)?;
    let originals = allowed
        .iter()
        .map(|folder| game.join("saves").join(folder))
        .collect::<Vec<_>>();
    if world_trust::permitted_many(
        root,
        &originals.iter().map(PathBuf::as_path).collect::<Vec<_>>(),
        &environment,
    )?
    .contains(&false)
    {
        return Err(INVALID.into());
    }
    let temp = view.join(TEMP);
    fs::create_dir(&temp).map_err(message)?;
    let intent = Intent {
        version: 1,
        attempt: attempt.into(),
        game_id: world_id(&game).map_err(message)?,
        view_id: world_id(&view).map_err(message)?,
        environment,
        allowed,
    };
    Ok(Prepared {
        game,
        parent,
        view,
        temp,
        leases,
        intent,
    })
}

impl Prepared {
    pub(super) fn arm(self) -> Result<Vec<File>, String> {
        let mut stage = tempfile::NamedTempFile::new_in(&self.game).map_err(message)?;
        serde_json::to_writer(&mut stage, &self.intent).map_err(|e| e.to_string())?;
        if stage.as_file().metadata().map_err(message)?.len() > 8 * 1024 * 1024 {
            return Err(INVALID.into());
        }
        stage.as_file().sync_all().map_err(message)?;
        stage
            .persist_noclobber(self.game.join(ACTIVE))
            .map_err(|e| e.to_string())?;
        let _ = self.parent.keep();
        Ok(self.leases)
    }
}

pub(super) struct Reclaimed {
    pub target: Option<PlayedTarget>,
    game: PathBuf,
    parent: PathBuf,
    retain: bool,
    compact: bool,
}

impl Reclaimed {
    pub(super) fn retire(self) -> Result<(), String> {
        fs::remove_file(self.game.join(ACTIVE)).map_err(message)?;
        if !self.retain {
            fs::remove_dir_all(self.parent).map_err(message)?;
        } else if self.compact {
            // The durable conflict payloads and recovery index live outside the game view.
            let view = self.parent.join(run_config::RUN_GAME);
            for name in ["saves", TEMP] {
                let path = view.join(name);
                if existing_dir(&path)? {
                    fs::remove_dir_all(path).map_err(message)?;
                }
            }
        }
        Ok(())
    }
}

pub(super) fn active(game: &Path) -> Result<bool, String> {
    match worlds::metadata(&game.join(ACTIVE)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(message(e)),
        Ok(m) if m.is_file() => Ok(true),
        _ => Err(INVALID.into()),
    }
}

fn binding(game: &Path, attempt: &str) -> Result<(PathBuf, PathBuf, PathBuf, Intent), String> {
    let game = game.canonicalize().map_err(message)?;
    let input = worlds::open_file(&game.join(ACTIVE), false).map_err(message)?;
    if input.metadata().map_err(message)?.len() > 8 * 1024 * 1024 {
        return Err(INVALID.into());
    }
    let intent: Intent =
        serde_json::from_reader(input.take(8 * 1024 * 1024)).map_err(|_| INVALID)?;
    if intent.version != 1
        || intent.attempt != attempt
        || uuid::Uuid::try_parse(attempt).is_err()
        || world_id(&game).map_err(message)? != intent.game_id
    {
        return Err(INVALID.into());
    }
    let runs = game.join(run_config::RUN_ROOT);
    let parent = runs.join(attempt);
    let view = parent.join(run_config::RUN_GAME);
    if !existing_dir(&runs)?
        || !existing_dir(&parent)?
        || world_id(&view).map_err(message)? != intent.view_id
    {
        return Err(INVALID.into());
    }
    Ok((game, parent, view, intent))
}

pub(super) fn bound(game: &Path, attempt: &str) -> Result<(), String> {
    binding(game, attempt).map(drop)
}

pub(super) fn reclaim(
    root: &Path,
    game: &Path,
    attempt: &str,
    normal_exit: bool,
) -> Result<Reclaimed, String> {
    let (game, parent, view, intent) = binding(game, attempt)?;
    let _leases = leases(&game, &intent.allowed, true)?;
    let evidence = if existing_dir(&view.join(TEMP))? {
        quick_play::confirmed(root, &view, &view.join(TEMP).join("quick-play.json"))
    } else {
        None
    };
    let projected = view.join("saves");
    if !existing_dir(&projected)? {
        return Err(INVALID.into());
    }
    if !existing_dir(&game.join("saves"))?
        && fs::read_dir(&projected)
            .map_err(message)?
            .next()
            .transpose()
            .map_err(message)?
            .is_some()
    {
        fs::create_dir(game.join("saves")).map_err(message)?;
    }
    let published = projection::merge(&game, &view, normal_exit)?;
    let conflicts = run_config::merge(&game, &view)?;
    let mut admit = Vec::new();
    let mut changed_after_publication = false;
    let mut target = match &evidence {
        Some(PlayedTarget::Server { .. }) => evidence.clone(),
        _ => None,
    };
    let verified = projection::verified_many(&game, &view, &published)?;
    for (row, verified) in published.iter().zip(verified) {
        if row.status == Status::Archived || !worlds::valid_folder(&row.folder) {
            continue;
        }
        let world = game.join("saves").join(&row.folder);
        let id = if row.status == Status::Unchanged {
            if !matches!(&evidence,Some(PlayedTarget::World(id)) if id==&row.projected_id)
                || !world_trust::permitted(root, &world, &intent.environment)?
            {
                continue;
            }
            row.original_id.as_ref()
        } else if verified {
            admit.push(world);
            row.published_id.as_ref()
        } else {
            changed_after_publication = true;
            None
        };
        if matches!(&evidence,Some(PlayedTarget::World(id)) if id==&row.projected_id) {
            target = id.cloned().map(PlayedTarget::World);
        }
    }
    if !admit.is_empty() {
        world_trust::admit_many(
            root,
            &admit.iter().map(PathBuf::as_path).collect::<Vec<_>>(),
            &intent.environment,
        )?;
    }
    let mut files = Vec::new();
    let unclassified = run_config::unclassified(&view);
    let compact = unclassified.is_ok() && !changed_after_publication;
    if let Ok(paths) = unclassified {
        files.extend(
            paths
                .into_iter()
                .map(|path| format!("{attempt}/game/{}", path.display())),
        );
    }
    if !compact {
        files.push(format!("{attempt}/game"));
    }
    for row in &published {
        let folder = &row.folder;
        match row.status {
            Status::Archived => files.push(format!("backups/{folder}")),
            Status::Conflict => files.push(format!("saves/{folder}")),
            _ => (),
        }
    }
    let retain = !files.is_empty() || !conflicts.is_empty();
    if !files.is_empty() {
        let mut stage = tempfile::NamedTempFile::new_in(&parent).map_err(message)?;
        serde_json::to_writer(&mut stage, &files).map_err(|e| e.to_string())?;
        stage.as_file().sync_all().map_err(message)?;
        stage
            .persist(parent.join("retained.json"))
            .map_err(|e| e.to_string())?;
    }
    Ok(Reclaimed {
        game,
        parent,
        target,
        retain,
        compact,
    })
}

pub fn recovery_directory(game: &Path) -> Result<PathBuf, String> {
    let path = game.join(run_config::RUN_ROOT);
    if !existing_dir(&path)? {
        return Err("No retained game files".into());
    }
    Ok(path)
}

pub fn retained_files(game: &Path) -> Result<Vec<String>, String> {
    let mut result = Vec::new();
    let runs = game.join(run_config::RUN_ROOT);
    if !existing_dir(&runs)? {
        return Ok(result);
    }
    for entry in fs::read_dir(runs).map_err(message)? {
        let path = entry.map_err(message)?.path();
        if !existing_dir(&path)? {
            return Err(INVALID.into());
        }
        let index = path.join("retained.json");
        match worlds::metadata(&index) {
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Ok(meta) if meta.is_file() && meta.len() <= 16 * 1024 * 1024 => (),
            _ => return Err(INVALID.into()),
        }
        let rows: Vec<String> = serde_json::from_reader(
            worlds::open_file(&index, false)
                .map_err(message)?
                .take(16 * 1024 * 1024),
        )
        .map_err(|_| INVALID)?;
        result.extend(rows);
    }
    result.sort_unstable();
    result.dedup();
    Ok(result)
}
