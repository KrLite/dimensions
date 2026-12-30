use super::*;
use crate::{library, prepare_instance};
use std::{fs::File, io::Read};
use zip::ZipArchive;

fn create(root: &Path) -> String {
    library::create(
        &root.join("instances"),
        "A".into(),
        "26.3".into(),
        Loader::Vanilla,
    )
    .unwrap()
    .id
}

fn bytes(root: &Path, id: &str) -> Vec<u8> {
    fs::read(root.join("instances").join(format!("{id}.json"))).unwrap()
}

fn fabric() -> Loader {
    Loader::Fabric(library::FABRIC_VERSION.into())
}

#[test]
fn incompatible_jvm_flags_block_switch_and_undo_before_publication() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let id = create(root);
    let java = library::JavaSettings {
        path: String::new(),
        args: vec!["-XX:+UseZGC".into(), "-XX:+ZGenerational".into()],
    };
    assert!(library::save_java(root, &id, java.clone()).is_err());
    change_version(root, &id, "1.21.11".into(), Loader::Vanilla).unwrap();
    library::save_java(root, &id, java).unwrap();
    let saved = bytes(root, &id);
    assert!(change_version(root, &id, "26.3".into(), Loader::Vanilla).is_err());
    assert!(undo_version(root, &id).is_err());
    assert_eq!(bytes(root, &id), saved);
    library::save_java(root, &id, library::JavaSettings::default()).unwrap();
    assert_eq!(undo_version(root, &id).unwrap().version, "26.3");
}

#[test]
fn changes_only_the_profile_even_across_concurrent_settings_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let instances = root.join("instances");
    let id = create(root);
    assert!(!can_undo_version(root, &id).unwrap());
    assert!(!root.join("games").exists());
    let java = library::JavaSettings {
        path: String::new(),
        args: vec!["-XX:+UseG1GC".into()],
    };
    let target = Profile {
        version: "1.21.11".into(),
        loader: fabric(),
    };
    let changed = switch(root, &id, Some(target), |cache, version, loader| {
        prepare_instance(cache, version, loader)?;
        assert!(runtime::instance_lock(root, &id).is_err());
        library::update(&instances, &id, "B".into(), 4096, false, true)?;
        library::played(&instances, &id)?;
        library::save_java(root, &id, java.clone())
    })
    .unwrap();
    assert_eq!(changed.version, "1.21.11");
    assert_eq!(changed.loader, fabric());
    assert_eq!(changed.java, java);
    assert_eq!(changed.name, "B");
    assert!(changed.pinned && changed.last_played > 0);
    assert_eq!(changed.memory_mb, 4096);
    assert_eq!(runtime::instance(root, &id).unwrap(), changed);
    assert!(can_undo_version(root, &id).unwrap());

    let other = library::duplicate(&instances, &id, "Other".into()).unwrap();
    assert!(!can_undo_version(root, &other.id).unwrap());
    library::update(&instances, &other.id, other.name, 2048, false, true).unwrap();
    let restored = undo_version(root, &id).unwrap();
    assert_eq!(
        restored,
        Instance {
            version: "26.3".into(),
            loader: Loader::Vanilla,
            pinned: false,
            ..changed
        }
    );
    assert_eq!(restored, runtime::instance(root, &id).unwrap());
    assert!(runtime::instance(root, &other.id).unwrap().pinned);
    assert!(!can_undo_version(root, &id).unwrap());
    assert!(undo_version(root, &id).is_err());
}

#[test]
fn preserves_explicit_java_and_rejects_legacy_player_records() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let java = library::JavaSettings {
        path: root.join("jdk").to_str().unwrap().into(),
        args: vec!["-ea".into()],
    };
    for legacy_player in [false, true] {
        let mut original = library::create_record(
            &root.join("instances"),
            library::Creation::new("Player".into(), None, None).unwrap(),
            "26.3".into(),
            Loader::Vanilla,
            4096,
            (
                java.clone(),
                library::LaunchSettings {
                    width: 1100,
                    ..Default::default()
                },
            ),
        )
        .unwrap();
        let id = original.id.clone();
        if legacy_player {
            let path = root.join("instances").join(format!("{id}.json"));
            let mut json: serde_json::Value =
                serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
            json["development"] = true.into();
            fs::write(path, serde_json::to_vec(&json).unwrap()).unwrap();
            original = load(&root.join("instances"), &id).unwrap().instance;
        }
        let changed = change_version(root, &id, "26.4.1".into(), fabric());
        if legacy_player {
            assert!(changed.is_err());
            assert_eq!(
                load(&root.join("instances"), &id).unwrap().instance,
                original
            );
        } else {
            assert_eq!(changed.unwrap().java, java);
            assert_eq!(undo_version(root, &id).unwrap(), original);
        }
    }
}

#[test]
fn latest_change_survives_noop_and_invalid_metadata_in_both_directions() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let id = create(root);
    let first = change_version(root, &id, "26.3".into(), fabric()).unwrap();
    let latest = change_version(root, &id, "26.4.1".into(), fabric()).unwrap();
    let saved = bytes(root, &id);
    assert_eq!(
        change_version(root, &id, "26.4.1".into(), fabric()).unwrap(),
        latest
    );
    for (game, loader) in [
        ("../26.3", Loader::Vanilla),
        ("26.3", Loader::Fabric("invalid".into())),
        ("26.3", Loader::Quilt(" ".into())),
    ] {
        assert!(change_version(root, &id, game.into(), loader).is_err());
        assert_eq!(bytes(root, &id), saved);
    }
    assert_eq!(undo_version(root, &id).unwrap(), first);
    assert!(!can_undo_version(root, &id).unwrap());

    // Library records may predate support checks. Never publish a broken rollback target.
    let old = library::create(
        &root.join("instances"),
        "Old".into(),
        "26.3".into(),
        Loader::Fabric("invalid".into()),
    )
    .unwrap();
    change_version(root, &old.id, "26.3".into(), Loader::Vanilla).unwrap();
    let saved = bytes(root, &old.id);
    assert!(undo_version(root, &old.id).is_err());
    assert_eq!(bytes(root, &old.id), saved);
}

#[test]
fn busy_archived_development_and_invalid_targets_cannot_switch_or_undo() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let id = create(root);
    change_version(root, &id, "26.3".into(), fabric()).unwrap();
    let reject = || {
        let before = bytes(root, &id);
        assert!(change_version(root, &id, "26.4.1".into(), Loader::Vanilla).is_err());
        assert!(undo_version(root, &id).is_err());
        assert_eq!(bytes(root, &id), before);
    };
    let guard = runtime::instance_lock(root, &id).unwrap();
    reject();
    drop(guard);
    for archived in [true, false] {
        library::batch_archive(&root.join("instances"), std::slice::from_ref(&id), archived)
            .unwrap();
        assert_eq!(can_undo_version(root, &id).unwrap(), !archived);
        if archived {
            reject();
        }
    }
    let dev = root.join("development");
    fs::create_dir(&dev).unwrap();
    for marker in [
        format!(r#"{{"id":"{id}","player":"Dev1","server":null}}"#),
        "{".into(),
    ] {
        fs::write(dev.join(format!("{id}.json")), marker).unwrap();
        reject();
        assert!(!can_undo_version(root, &id).unwrap());
    }
    for bad in [format!("../{id}"), uuid::Uuid::now_v7().to_string()] {
        assert!(change_version(root, &bad, "26.4.1".into(), Loader::Vanilla).is_err());
        assert!(undo_version(root, &bad).is_err());
        assert!(can_undo_version(root, &bad).is_err());
    }
}

fn requires_copy(root: &Path, id: &str) {
    let before = bytes(root, id);
    assert!(!can_undo_version(root, id).unwrap());
    for result in [
        change_version(root, id, "26.4.1".into(), Loader::Vanilla),
        undo_version(root, id),
    ] {
        assert!(result.unwrap_err().contains("independent copy"));
        assert_eq!(bytes(root, id), before);
    }
}

#[test]
fn only_empty_save_and_backup_folders_are_safe_in_the_configured_games_location() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let id = create(root);
    let games = root.join("custom");
    preferences::save(
        root,
        preferences::Preferences {
            games: games.to_str().unwrap().into(),
            ..Default::default()
        },
    )
    .unwrap();
    let game = games.join(&id);
    let saves = game.join("saves");
    fs::create_dir_all(&saves).unwrap();
    fs::create_dir(game.join("backups")).unwrap();
    change_version(root, &id, "26.3".into(), fabric()).unwrap();
    assert!(can_undo_version(root, &id).unwrap());
    for folder in ["saves/unfinished", "backups/unknown"] {
        let path = game.join(folder);
        fs::create_dir(&path).unwrap();
        requires_copy(root, &id);
        fs::remove_dir(path).unwrap();
    }
    for name in ["backups/world.zip", "saves/.unknown"] {
        let path = game.join(name);
        fs::write(&path, "original").unwrap();
        requires_copy(root, &id);
        assert_eq!(fs::read_to_string(&path).unwrap(), "original");
        fs::remove_file(path).unwrap();
    }
    fs::remove_dir(&saves).unwrap();
    fs::write(&saves, "not a directory").unwrap();
    requires_copy(root, &id);
    fs::remove_file(&saves).unwrap();
    fs::create_dir_all(saves.join("Valley")).unwrap();
    let world = saves.join("Valley/level.dat");
    fs::write(&world, "original world").unwrap();
    requires_copy(root, &id);
    assert_eq!(fs::read_to_string(world).unwrap(), "original world");
    assert!(!root.join("games").exists());
}

#[test]
fn custom_world_markers_block_switch_and_undo_without_publishing_a_backup() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let id = create(root);
    change_version(root, &id, "26.3".into(), fabric()).unwrap();
    let game = runtime::game_dir(root, &id).unwrap();
    fs::write(game.join("options.txt"), "settings").unwrap();
    let custom = game.join("custom/dimension");
    fs::create_dir_all(&custom).unwrap();
    for name in ["level.dat", "level.dat_old", "LEVEL.DAT_OLD"] {
        let marker = custom.join(name);
        fs::write(&marker, "world").unwrap();
        requires_copy(root, &id);
        assert_eq!(fs::read(&marker).unwrap(), b"world");
        assert!(!game.join(".dimensions-backups").exists());
        fs::remove_file(marker).unwrap();
    }
    assert!(can_undo_version(root, &id).unwrap());
    let before = bytes(root, &id);
    let error = switch(root, &id, None, |_, _, _| {
        fs::write(custom.join("level.dat_old"), "recovery").unwrap();
        Ok(())
    })
    .unwrap_err();
    assert_eq!(error, COPY);
    assert_eq!(bytes(root, &id), before);
    assert!(!game.join(".dimensions-backups").exists());
}

#[test]
fn late_world_or_archive_during_preparation_cancels_publication() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    for archive in [false, true] {
        let id = create(root);
        let game = runtime::game_dir(root, &id).unwrap();
        fs::write(game.join("options.txt"), "original").unwrap();
        let target = Profile {
            version: "26.4.1".into(),
            loader: fabric(),
        };
        let result = switch(root, &id, Some(target), |cache, version, loader| {
            prepare_instance(cache, version, loader)?;
            if archive {
                library::batch_archive(&root.join("instances"), std::slice::from_ref(&id), true)?;
            } else {
                fs::create_dir_all(game.join("saves/new world")).unwrap();
            }
            Ok(())
        });
        assert!(result.is_err());
        let row = load(&root.join("instances"), &id).unwrap().instance;
        assert_eq!(row.archived, archive);
        assert_eq!(row.version, "26.3");
        assert_eq!(row.loader, Loader::Vanilla);
        assert_eq!(
            fs::read_to_string(game.join("options.txt")).unwrap(),
            "original"
        );
        assert!(!can_undo_version(root, &id).unwrap());
        let dir = game.join(".dimensions-backups");
        assert!(!dir.exists() || fs::read_dir(dir).unwrap().next().is_none());
    }
}

#[test]
fn recovery_contains_independent_mods_and_config_but_undo_preserves_user_edits() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let id = create(root);
    let game = runtime::game_dir(root, &id).unwrap();
    let inputs = [
        "mods/a.jar",
        "mods/b.jar.disabled",
        "config/mod/values.json",
        "defaultconfigs/common.toml",
        "options.txt",
    ];
    for file in inputs.into_iter().chain(["screenshots/private.png"]) {
        let path = game.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, file).unwrap();
    }
    let original = runtime::instance(root, &id).unwrap();
    change_version(root, &id, "26.3".into(), fabric()).unwrap();
    let dir = game.join(".dimensions-backups");
    let snapshot = fs::read_dir(&dir).unwrap().next().unwrap().unwrap().path();
    for file in inputs {
        fs::write(game.join(file), "edited").unwrap();
    }
    assert_eq!(undo_version(root, &id).unwrap(), original);
    let mut zip = ZipArchive::new(File::open(snapshot).unwrap()).unwrap();
    let profile: Profile = serde_json::from_reader(zip.by_name("profile.json").unwrap()).unwrap();
    assert!(profile.matches(&original));
    assert!(zip.by_name("screenshots/private.png").is_err());
    for file in inputs {
        let mut content = String::new();
        zip.by_name(file)
            .unwrap()
            .read_to_string(&mut content)
            .unwrap();
        assert_eq!(content, file);
        assert_eq!(fs::read_to_string(game.join(file)).unwrap(), "edited");
    }
}

#[test]
fn unavailable_recovery_storage_preserves_both_record_and_user_files() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let id = create(root);
    change_version(root, &id, "26.3".into(), fabric()).unwrap();
    let game = runtime::game_dir(root, &id).unwrap();
    let before = bytes(root, &id);
    for path in [".dimensions-backups", "options.txt"] {
        fs::write(game.join(path), path).unwrap();
    }
    assert!(undo_version(root, &id).is_err());
    assert!(change_version(root, &id, "1.21.11".into(), fabric()).is_err());
    assert_eq!(bytes(root, &id), before);
    for path in [".dimensions-backups", "options.txt"] {
        assert_eq!(fs::read_to_string(game.join(path)).unwrap(), path);
    }
}

#[cfg(unix)]
#[test]
fn links_never_authorize_version_changes_or_route_backups_outside_the_instance() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let id = create(root);
    change_version(root, &id, "26.3".into(), fabric()).unwrap();
    let game = root.join("games").join(&id);
    let outside = root.join("outside");
    fs::create_dir(&outside).unwrap();
    fs::rename(&game, root.join("original")).unwrap();
    symlink(&outside, &game).unwrap();
    requires_copy(root, &id);
    fs::remove_file(&game).unwrap();
    fs::rename(root.join("original"), &game).unwrap();
    fs::remove_file(game.join("runtime.lock")).unwrap();
    for (name, target) in [
        ("saves", outside.clone()),
        ("backups", outside.join("missing")),
        ("custom", outside.clone()),
        ("runtime.lock", outside.join("lock")),
    ] {
        symlink(target, game.join(name)).unwrap();
        requires_copy(root, &id);
        fs::remove_file(game.join(name)).unwrap();
    }
    fs::create_dir(game.join("config")).unwrap();
    fs::write(game.join("options.txt"), "original").unwrap();
    let before = bytes(root, &id);
    for name in ["mods", "config/nested", ".dimensions-backups"] {
        symlink(&outside, game.join(name)).unwrap();
        assert!(undo_version(root, &id).is_err());
        assert_eq!(bytes(root, &id), before);
        fs::remove_file(game.join(name)).unwrap();
    }
    assert!(fs::read_dir(&outside).unwrap().next().is_none());
    fs::hard_link(game.join("options.txt"), game.join("config/alias")).unwrap();
    assert!(undo_version(root, &id).is_err());
    assert_eq!(bytes(root, &id), before);
}

#[test]
fn recorded_backup_restores_only_to_a_named_independent_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let id = create(root);
    let game = runtime::game_dir(root, &id).unwrap();
    fs::create_dir(game.join("mods")).unwrap();
    fs::write(game.join("mods/example.jar"), "mod").unwrap();
    fs::write(game.join("options.txt"), "recorded").unwrap();
    change_version(root, &id, "26.4.1".into(), fabric()).unwrap();

    let mod_backup = game
        .join(".dimensions-backups")
        .join(uuid::Uuid::now_v7().to_string());
    fs::create_dir(&mod_backup).unwrap();
    fs::write(mod_backup.join("mod.jar"), b"unrelated").unwrap();
    let previews = version_backups(root, &id).unwrap();
    assert_eq!(previews.len(), 1);
    let preview = &previews[0];
    assert_eq!(preview.source_id, id);
    assert_eq!(preview.version, "26.3");
    assert_eq!(preview.loader, Loader::Vanilla);
    assert_eq!(preview.file_count, 2);
    assert!(restore_version_backup(root, preview, "Copy".into(), "wrong").is_err());

    let copy = restore_version_backup(
        root,
        preview,
        "Recovered environment".into(),
        &preview.confirmation,
    )
    .unwrap();
    assert_ne!(copy.id, id);
    assert_eq!(copy.name, "Recovered environment");
    assert_eq!(copy.version, "26.3");
    assert_eq!(fs::read(game.join("options.txt")).unwrap(), b"recorded");
    let restored = runtime::game_dir(root, &copy.id).unwrap();
    assert_eq!(fs::read(restored.join("mods/example.jar")).unwrap(), b"mod");
    assert_eq!(fs::read(restored.join("options.txt")).unwrap(), b"recorded");
    assert!(!restored.join("saves").exists());
}

#[test]
fn stale_or_corrupt_recorded_backups_never_publish_a_copy() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let id = create(root);
    let game = runtime::game_dir(root, &id).unwrap();
    fs::write(game.join("options.txt"), "recorded").unwrap();
    change_version(root, &id, "26.4.1".into(), fabric()).unwrap();
    let preview = version_backups(root, &id).unwrap().pop().unwrap();
    let backup = game.join(".dimensions-backups").join(&preview.backup_id);
    fs::write(&backup, "corrupt").unwrap();
    let before = library::list(&root.join("instances")).unwrap();
    assert!(
        restore_version_backup(
            root,
            &preview,
            "Must not exist".into(),
            &preview.confirmation,
        )
        .is_err()
    );
    assert_eq!(library::list(&root.join("instances")).unwrap(), before);

    assert!(version_backups(root, &id).is_err());
}
