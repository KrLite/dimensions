use crate::{
    library::{self, Instance, PlayedTarget},
    migration, server_book, world_index, worlds,
};
use serde::Deserialize;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

pub struct RecentPlay {
    pub instance_id: String,
    pub world_id: Option<String>,
    pub server_id: Option<String>,
}

pub fn recent_play(root: &Path) -> Result<Option<RecentPlay>, String> {
    let mut rows = library::list(&root.join("instances"))?;
    rows.retain(|row| !row.archived && matches!(migration::development(root, row), Ok(None)));
    let Some(row) = rows
        .iter()
        .filter(|r| r.last_played > 0)
        .max_by_key(|row| row.last_played)
    else {
        return Ok(None);
    };
    let mut target = RecentPlay {
        instance_id: row.id.clone(),
        world_id: None,
        server_id: None,
    };
    match &row.last_target {
        Some(PlayedTarget::World(id)) => {
            if world_index::for_launch(root, row, id).is_ok() {
                target.world_id = Some(id.clone());
            }
        }
        Some(PlayedTarget::Server { id, address })
            if server_book::list(root, &rows)?
                .iter()
                .any(|server| &server.id == id && &server.address == address) =>
        {
            target.server_id = Some(id.clone());
        }
        _ => (),
    }
    Ok(Some(target))
}

pub(super) fn prepare(
    cmd: &mut Command,
    root: &Path,
    row: &Instance,
    game: &Path,
    temp: &Path,
    world_id: Option<&str>,
) -> Result<Option<PathBuf>, String> {
    let folder = world_id
        .map(|id| world_index::for_launch(root, row, id))
        .transpose()?;
    if !super::supports_quick_play(&row.version) {
        return Ok(None);
    }
    if let Some(folder) = folder.filter(|f| !f.starts_with('-')) {
        cmd.arg("--quickPlaySingleplayer").arg(folder);
    }
    // A fresh per-process file prevents a failed join from reusing last session's evidence.
    let path = temp.join("quick-play.json");
    cmd.arg("--quickPlayPath").arg(
        path.strip_prefix(game)
            .map_err(|_| "Invalid session directory")?,
    );
    Ok(Some(path))
}

#[derive(Deserialize)]
struct Log {
    #[serde(rename = "type")]
    kind: String,
    id: String,
    #[serde(rename = "lastPlayedTime")]
    time: String,
    gamemode: String,
}

pub(super) fn confirmed(root: &Path, row: &Instance, file: &Path) -> Option<PlayedTarget> {
    const LIMIT: u64 = 64 * 1024;
    let input = worlds::open_file(file, false).ok()?;
    if input.metadata().ok()?.len() > LIMIT {
        return None;
    }
    let [event]: [Log; 1] = serde_json::from_reader(input.take(LIMIT + 1)).ok()?;
    if event.time.is_empty()
        || !matches!(
            event.gamemode.as_str(),
            "creative" | "survival" | "spectator" | "adventure"
        )
    {
        return None;
    }
    match event.kind.as_str() {
        "singleplayer" => {
            let entry = world_index::list(root, std::slice::from_ref(row))
                .ok()?
                .into_iter()
                .find(|w| w.folder == event.id)?;
            Some(PlayedTarget::World(entry.id))
        }
        "multiplayer" => {
            let address = server_book::canonical_address(&event.id)?;
            let rows = library::list(&root.join("instances")).ok()?;
            let entry = server_book::list(root, &rows)
                .ok()?
                .into_iter()
                .find(|s| s.address == address)?;
            Some(PlayedTarget::Server {
                id: entry.id,
                address,
            })
        }
        _ => None,
    }
}

pub(super) fn settle(
    root: &Path,
    instance: &str,
    target: Option<PlayedTarget>,
    session: super::Session,
) -> Result<(), String> {
    let world = match &target {
        Some(PlayedTarget::World(id)) => Some(id.clone()),
        _ => None,
    };
    library::record_success(&root.join("instances"), instance, target)?;
    // The world index takes its own instance lock. Only release ours once
    // a subsequent launch can no longer overtake this history update.
    drop(session);
    if let Some(id) = world {
        let _ = world_index::record_opened(root, &id, instance);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn only_fresh_native_entry_evidence_can_promote_a_target() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let row = library::create(
            &root.join("instances"),
            "Player".into(),
            "1.20.1".into(),
            library::Loader::Vanilla,
        )
        .unwrap();
        assert!(recent_play(root).unwrap().is_none());
        let game = super::super::game_dir(root, &row.id).unwrap();
        let save = game.join("saves/New World");
        fs::create_dir_all(&save).unwrap();
        fs::write(save.join("level.dat"), b"test").unwrap();
        let world = world_index::list(root, std::slice::from_ref(&row))
            .unwrap()
            .pop()
            .unwrap();
        let tmp = tempfile::tempdir_in(&game).unwrap();
        let mut cmd = Command::new("java");
        let file = prepare(&mut cmd, root, &row, &game, tmp.path(), Some(&world.id))
            .unwrap()
            .unwrap();
        assert!(cmd.get_args().take(3).eq([
            "--quickPlaySingleplayer",
            "New World",
            "--quickPlayPath"
        ]));
        assert!(confirmed(root, &row, &file).is_none());
        let event = |kind: &str, id: &str| {
            fs::write(&file,serde_json::json!([{"type":kind,"id":id,"lastPlayedTime":"2026-01-01T01:02:03Z","gamemode":"survival"}]).to_string()).unwrap();
            confirmed(root, &row, &file)
        };
        assert!(event("realms", "New World").is_none());
        assert!(event("singleplayer", "../New World").is_none());
        let settle_target = |target| {
            let session = super::super::Session {
                #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
                _registration: None,
                _instance: super::super::instance_lock(root, &row.id).unwrap(),
            };
            settle(root, &row.id, target, session).unwrap();
        };
        settle_target(event("singleplayer", "New World"));
        assert_eq!(recent_play(root).unwrap().unwrap().world_id, Some(world.id));
        assert_eq!(
            world_index::list(root, std::slice::from_ref(&row)).unwrap()[0]
                .last_instance
                .as_ref(),
            Some(&row.id)
        );
        let s =
            server_book::save(root, None, "Here".into(), "localhost".into(), None, None).unwrap();
        assert!(event("multiplayer", "unknown.local").is_none());
        settle_target(event("multiplayer", "LOCALHOST:25565"));
        assert_eq!(
            recent_play(root).unwrap().unwrap().server_id.as_ref(),
            Some(&s.id)
        );
        server_book::save(root, Some(&s.id), s.name, "other.local".into(), None, None).unwrap();
        let fallback = recent_play(root).unwrap().unwrap();
        assert!(fallback.server_id.is_none() && fallback.world_id.is_none());
        assert_eq!(fallback.instance_id, row.id);
        fs::write(&file, b"{} ").unwrap();
        assert!(confirmed(root, &row, &file).is_none());
    }
}
