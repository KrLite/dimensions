use super::*;
use crate::{assets::tests::archive, worlds::tests::save};

const ENTRY: &str = "data/example/function/load.mcfunction";

fn pack(game: &Path) -> PathBuf {
    let source = game.join("water.zip");
    archive(&source, &["pack.mcmeta", ENTRY]);
    source
}

#[test]
fn replacing_a_world_during_download_never_installs_into_the_replacement() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path();
    let world = save(game);
    let old = game.join("original");
    let result = download_datapack(game, "Valley", || {
        fs::rename(&world, &old).unwrap();
        save(game);
        Ok(pack(game))
    });
    assert!(result.is_err());
    assert!(!game.join("backups").exists());
    for dir in [&world, &old] {
        assert!(!dir.join("datapacks").exists());
        assert_eq!(fs::read(dir.join("level.dat")).unwrap(), b"damaged");
    }
}

#[test]
fn each_change_backs_up_the_previous_files_without_editing_world_data() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path();
    let world = save(game);
    let source = pack(game);
    let bytes = fs::read(&source).unwrap();
    let dir = world.join("datapacks");
    let lock = world.join("session.lock");
    let backups = game.join("backups");
    assert!(list_datapacks(game, "Valley").unwrap().is_empty());
    assert!(!dir.exists() && !backups.exists() && !lock.exists());

    import_datapack(game, "Valley", &source).unwrap();
    assert_eq!(fs::read(dir.join("water.zip")).unwrap(), bytes);
    assert!(!backups.join("Valley/datapacks").exists());
    assert!(!lock.exists());
    let expected = |name: &str, enabled| Pack {
        name: name.into(),
        enabled,
        valid: true,
        bytes: bytes.len() as u64,
        folder: false,
    };
    assert_eq!(
        list_datapacks(game, "Valley").unwrap(),
        [expected("water.zip", true)]
    );

    fs::write(&lock, b"stale").unwrap();
    toggle_datapack(game, "Valley", "water.zip").unwrap();
    assert!(!dir.join("water.zip").exists());
    assert_eq!(
        list_datapacks(game, "Valley").unwrap(),
        [expected("water.zip.disabled", false)]
    );
    toggle_datapack(game, "Valley", "water.zip.disabled").unwrap();
    assert_eq!(fs::read(dir.join("water.zip")).unwrap(), bytes);
    assert!(!dir.join("water.zip.disabled").exists());
    assert_eq!(fs::read(&lock).unwrap(), b"stale");
    assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"damaged");
    for name in ["Valley", "Valley (2)", "Valley (3)"] {
        let backup = backups.join(name);
        assert_eq!(fs::read(backup.join("level.dat")).unwrap(), b"damaged");
        assert_eq!(
            fs::read(backup.join("region/r.0.0.mca")).unwrap(),
            b"original"
        );
        assert!(!backup.join("session.lock").exists());
    }
    assert_eq!(
        fs::read(backups.join("Valley (2)/datapacks/water.zip")).unwrap(),
        bytes
    );
    assert_eq!(
        fs::read(backups.join("Valley (3)/datapacks/water.zip.disabled")).unwrap(),
        bytes
    );
}

fn rejected(game: &Path, folder: &str, source: &Path) {
    assert!(list_datapacks(game, folder).is_err(), "{folder}");
    assert!(import_datapack(game, folder, source).is_err(), "{folder}");
    assert!(
        toggle_datapack(game, folder, "water.zip").is_err(),
        "{folder}"
    );
}

#[test]
fn only_existing_saves_with_regular_level_data_are_addressable() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path();
    let source = pack(game);
    rejected(game, "Valley", &source);
    assert!(!game.join("saves").exists());
    let world = save(game);
    let backup = game.join("backups/Only");
    fs::create_dir_all(backup.join("datapacks")).unwrap();
    fs::write(backup.join("level.dat"), b"backup").unwrap();
    fs::copy(&source, backup.join("datapacks/water.zip")).unwrap();
    for folder in [
        "",
        ".",
        "..",
        "Only",
        "../backups/Only",
        "..\\backups\\Only",
        "./Valley",
        "../saves/Valley",
        "C:world",
        world.to_str().unwrap(),
    ] {
        rejected(game, folder, &source);
    }
    assert!(!game.join("saves/Only").exists());
    assert!(backup.join("datapacks/water.zip").is_file());
    fs::remove_file(world.join("level.dat")).unwrap();
    rejected(game, "Valley", &source);
    fs::create_dir(world.join("level.dat")).unwrap();
    rejected(game, "Valley", &source);
    assert!(!world.join("datapacks").exists());
    assert!(!game.join("backups/Valley").exists());
}

#[test]
fn rejects_non_data_and_unsafe_archives_before_backup_and_only_disables_invalid_zips() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path();
    let world = save(game);
    let source = game.join("water.zip");
    for entries in [
        &[ENTRY][..],
        &["pack.mcmeta", "assets/example/textures/sky.png"],
        &["pack.mcmeta", "shaders/sky.fsh"],
        &["pack.mcmeta", "data/readme.txt"],
        &["pack.mcmeta", "data/NotValid/file"],
        &["wrapped/pack.mcmeta", "wrapped/data/test/file"],
        &["pack.mcmeta", ENTRY, "../escape"],
        &["pack.mcmeta", ENTRY, "data/test/..\\escape"],
    ] {
        archive(&source, entries);
        assert!(
            import_datapack(game, "Valley", &source).is_err(),
            "{entries:?}"
        );
    }
    assert!(!world.join("datapacks").exists());
    let dir = world.join("datapacks");
    fs::create_dir(&dir).unwrap();
    archive(&dir.join("water.zip"), &["pack.mcmeta"]);
    let packs = list_datapacks(game, "Valley").unwrap();
    assert!(packs[0].enabled && !packs[0].valid);
    assert!(!game.join("backups").exists());
    toggle_datapack(game, "Valley", "water.zip").unwrap();
    assert!(toggle_datapack(game, "Valley", "water.zip.disabled").is_err());
    assert!(dir.join("water.zip.disabled").is_file());
    assert!(!dir.join("water.zip").exists());
    assert!(!game.join("backups/Valley (2)").exists());
}

#[test]
fn lists_read_only_folders_and_never_overwrites_either_zip_state() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path();
    let world = save(game);
    let source = pack(game);
    let dir = world.join("datapacks");
    let folder = dir.join("folder.zip");
    fs::create_dir_all(folder.join("data/example/function")).unwrap();
    fs::write(folder.join("pack.mcmeta"), b"{}").unwrap();
    assert!(!list_datapacks(game, "Valley").unwrap()[0].valid);
    fs::write(folder.join(ENTRY), b"say hello").unwrap();
    assert!(!list_datapacks(game, "Valley").unwrap()[0].valid);
    fs::write(
        folder.join("pack.mcmeta"),
        br#"{"pack":{"description":"Sample","min_format":[80,0],"max_format":[81,0]}}"#,
    )
    .unwrap();
    let packs = list_datapacks(game, "Valley").unwrap();
    assert!(packs[0].folder && packs[0].valid && packs[0].enabled);
    fs::copy(&source, world.join("outside.zip")).unwrap();
    for name in [
        "folder.zip",
        "../outside.zip",
        "..\\outside.zip",
        source.to_str().unwrap(),
    ] {
        assert!(toggle_datapack(game, "Valley", name).is_err());
    }
    assert!(world.join("outside.zip").is_file());
    assert!(import_datapack(game, "Valley", &game.join("saves/../water.zip")).is_err());
    import_datapack(game, "Valley", &source).unwrap();
    let active = dir.join("water.zip");
    let disabled = dir.join("water.zip.disabled");
    assert!(import_datapack(game, "Valley", &source).is_err());
    fs::rename(&active, &disabled).unwrap();
    assert!(import_datapack(game, "Valley", &source).is_err());
    fs::write(&active, b"keep").unwrap();
    for name in ["water.zip", "water.zip.disabled"] {
        assert!(toggle_datapack(game, "Valley", name).is_err());
    }
    assert_eq!(fs::read(active).unwrap(), b"keep");
    assert_eq!(fs::read(disabled).unwrap(), fs::read(source).unwrap());
    assert_eq!(fs::read(folder.join(ENTRY)).unwrap(), b"say hello");
    assert!(!game.join("backups/Valley (2)").exists());
}

#[test]
fn busy_world_or_failed_backup_leaves_the_save_untouched() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path();
    let world = save(game);
    let source = pack(game);
    let dir = world.join("datapacks");
    fs::create_dir(&dir).unwrap();
    fs::copy(&source, dir.join("old.zip")).unwrap();
    let path = world.join("session.lock");
    let lock = File::create_new(&path).unwrap();
    lock.lock().unwrap();
    let refused = || {
        assert!(import_datapack(game, "Valley", &source).is_err());
        assert!(toggle_datapack(game, "Valley", "old.zip").is_err());
        assert_eq!(
            fs::read(dir.join("old.zip")).unwrap(),
            fs::read(&source).unwrap()
        );
        assert!(!dir.join("old.zip.disabled").exists() && !dir.join("water.zip").exists());
        assert_eq!(fs::read(world.join("level.dat")).unwrap(), b"damaged");
        assert_eq!(fs::read_dir(game.join("saves")).unwrap().count(), 1);
    };
    refused();
    assert!(!game.join("backups").exists());
    drop(lock);
    fs::remove_file(&path).unwrap();
    fs::write(game.join("backups"), b"occupied").unwrap();
    refused();
    assert!(!path.exists());
    assert_eq!(fs::read(game.join("backups")).unwrap(), b"occupied");
}

#[test]
fn missing_session_is_reserved_through_publication_and_replacements_survive_cleanup() {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path();
    let world = save(game);
    let path = world.join("session.lock");
    let save = Save::open(game, "Valley").unwrap();
    save.backup_then(|| {
        assert!(game.join("backups/Valley/level.dat").is_file());
        assert!(!game.join("backups/Valley/session.lock").exists());
        assert!(path.is_file());
        #[cfg(any(target_os = "linux", windows))]
        assert!(File::open(&path)?.try_lock().is_err());
        fs::rename(&path, game.join("old.lock"))?;
        fs::write(&path, b"replacement")
    })
    .unwrap();
    assert_eq!(fs::read(path).unwrap(), b"replacement");
}

#[cfg(unix)]
#[test]
fn refuses_linked_sources_worlds_packs_locks_and_backup_paths() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path();
    let world = save(game);
    let outside = tempfile::tempdir().unwrap();
    let source = pack(outside.path());
    symlink(&world, game.join("saves/alias")).unwrap();
    rejected(game, "alias", &source);
    symlink(outside.path(), game.join("linked")).unwrap();
    assert!(import_datapack(game, "Valley", &game.join("linked/water.zip")).is_err());
    symlink(&source, game.join("alias.zip")).unwrap();
    assert!(import_datapack(game, "Valley", &game.join("alias.zip")).is_err());
    let dir = world.join("datapacks");
    symlink(outside.path(), &dir).unwrap();
    rejected(game, "Valley", &source);
    fs::remove_file(&dir).unwrap();
    fs::create_dir(&dir).unwrap();
    let active = dir.join("water.zip");
    symlink(&source, &active).unwrap();
    rejected(game, "Valley", &source);
    fs::remove_file(&active).unwrap();
    fs::hard_link(&source, &active).unwrap();
    rejected(game, "Valley", &source);
    fs::remove_file(&active).unwrap();
    fs::copy(&source, &active).unwrap();
    for path in [
        dir.join("water.zip.disabled"),
        world.join("session.lock"),
        game.join("backups"),
        world.join("region/link"),
    ] {
        symlink(outside.path().join("missing"), &path).unwrap();
        assert!(toggle_datapack(game, "Valley", "water.zip").is_err());
        assert!(path.is_symlink());
        fs::remove_file(path).unwrap();
    }
    assert_eq!(fs::read(active).unwrap(), fs::read(source).unwrap());
    assert!(!outside.path().join("missing").exists());
}
