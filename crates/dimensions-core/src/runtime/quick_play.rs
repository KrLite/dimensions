use crate::{
    library::{self, Instance, PlayedTarget},
    server_book, world_index, worlds,
};
use serde::Deserialize;
use std::{
    io::Read,
    path::{Path, PathBuf},
    process::Command,
};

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
    if let Some(name) = &folder {
        let projected = game.join("saves").join(name);
        if !worlds::metadata(&projected).is_ok_and(|m| m.is_dir())
            || !worlds::metadata(&projected.join("level.dat")).is_ok_and(|m| m.is_file())
        {
            return Err("The selected world is not available in this session".into());
        }
    }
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

pub(super) fn confirmed(root: &Path, game: &Path, file: &Path) -> Option<PlayedTarget> {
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
            if !worlds::valid_folder(&event.id) {
                return None;
            }
            let saves = game.join("saves");
            if !worlds::metadata(&saves).ok()?.is_dir() {
                return None;
            }
            let world = saves.join(event.id);
            let id = world_index::scan::world_id(&world).ok()?;
            worlds::metadata(&world.join("level.dat"))
                .ok()?
                .is_file()
                .then_some(PlayedTarget::World(id))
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
    promote: bool,
) -> Result<(), String> {
    let super::Session {
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        registration,
        instance: instance_lock,
        worlds,
        game,
    } = session;
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    let finished = {
        drop(worlds);
        super::reconnect::finish(root, &game, instance, registration, promote, target)?
    };
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    let outcome = finished.outcome.clone();
    drop(instance_lock);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    let outcome: Option<(library::settlement::Key, PlayedTarget)> = None;
    if let Some((key, PlayedTarget::World(id))) = outcome {
        world_index::record_opened_if_latest(root, &id, instance, &key)?;
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        {
            let _guard = super::instance_lock(root, instance)?;
            finished.retire()?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::continue_target::{Destination, select as recent_play};
    use std::fs;

    #[test]
    fn recent_play_uses_stable_success_order_across_reverse_settlement() {
        let root = tempfile::tempdir().unwrap();
        let instances = root.path().join("instances");
        let first = library::create(
            &instances,
            "First".into(),
            "1.20.1".into(),
            library::Loader::Vanilla,
        )
        .unwrap();
        let second = library::create(
            &instances,
            "Second".into(),
            "1.20.1".into(),
            library::Loader::Vanilla,
        )
        .unwrap();
        let newer = library::settlement::Key {
            completed_at: 20,
            attempt: "b".into(),
        };
        let older = library::settlement::Key {
            completed_at: 20,
            attempt: "a".into(),
        };
        library::settlement::record(&instances, &second.id, newer, None).unwrap();
        library::settlement::record(&instances, &first.id, older, None).unwrap();
        assert_eq!(
            recent_play(root.path()).unwrap().unwrap().instance_id,
            second.id
        );
    }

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
        crate::world_trust::admit(
            root,
            &save,
            &crate::world_trust::environment(&game, &row).unwrap(),
        )
        .unwrap();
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
        assert!(confirmed(root, &game, &file).is_none());
        let event = |kind: &str, id: &str| {
            fs::write(&file,serde_json::json!([{"type":kind,"id":id,"lastPlayedTime":"2026-01-01T01:02:03Z","gamemode":"survival"}]).to_string()).unwrap();
            confirmed(root, &game, &file)
        };
        assert!(event("realms", "New World").is_none());
        assert!(event("singleplayer", "../New World").is_none());
        let settle_target = |target| {
            let game = super::super::game_dir(root, &row.id).unwrap();
            let lock = super::super::instance_lock(root, &row.id).unwrap();
            let log = tempfile::NamedTempFile::new_in(&game)
                .unwrap()
                .persist(game.join("launcher.log"))
                .unwrap();
            fs::write(
                game.join("launcher.log"),
                concat!(
                    "[Render thread/INFO]: Created: minecraft:textures/atlas/gui.png-atlas\n",
                    "[Render thread/INFO]: Stopping!\n"
                ),
            )
            .unwrap();
            let attempt = uuid::Uuid::now_v7().to_string();
            let registration = super::super::reconnect::register(
                root,
                super::super::reconnect::Attempt {
                    id: &row.id,
                    attempt: &attempt,
                    attempted_at: 1,
                    demo: false,
                    promote: true,
                    log: &game.join("launcher.log"),
                },
                std::process::id(),
                #[cfg(windows)]
                (1, 1),
            )
            .unwrap();
            drop(log);
            let session = super::super::Session {
                registration,
                instance: lock,
                worlds: Vec::new(),
                game,
            };
            settle(root, &row.id, target, session, true).unwrap();
        };
        settle_target(event("singleplayer", "New World"));
        assert_eq!(
            recent_play(root).unwrap().unwrap().destination,
            Destination::World { world_id: world.id }
        );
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
        // No usable account means we can continue the instance but never assume a server identity.
        assert_eq!(
            recent_play(root).unwrap().unwrap().destination,
            Destination::Instance
        );
        assert!(
            matches!(crate::runtime::instance(root,&row.id).unwrap().last_target,Some(PlayedTarget::Server{id,..}) if id==s.id)
        );
        server_book::save(root, Some(&s.id), s.name, "other.local".into(), None, None).unwrap();
        let fallback = recent_play(root).unwrap().unwrap();
        assert_eq!(fallback.destination, Destination::Instance);
        assert_eq!(fallback.instance_id, row.id);
        fs::write(&file, b"{} ").unwrap();
        assert!(confirmed(root, &game, &file).is_none());
    }
}
