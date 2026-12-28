use super::*;
use crate::library::Loader;
use flate2::{Compression, write::GzEncoder};
use std::{fs, path::PathBuf};

fn instance(root: &Path, loader: Loader) -> Instance {
    library::create(
        &root.join("instances"),
        "Local".into(),
        "1.21.11".into(),
        loader,
    )
    .unwrap()
}

fn game(root: &Path, row: &Instance) -> PathBuf {
    root.join("games").join(&row.id)
}

fn save(root: &Path, row: &Instance, folder: &str) -> PathBuf {
    let world = game(root, row).join("saves").join(folder);
    fs::create_dir_all(&world).unwrap();
    fs::write(world.join("level.dat"), b"damaged nbt").unwrap();
    world
}

fn level(name: &str) -> Vec<u8> {
    let mut gzip = GzEncoder::new(Vec::new(), Compression::fast());
    gzip.write_all(b"\x0a\0\0\x0a\0\x04Data\x08\0\x09LevelName")
        .unwrap();
    gzip.write_all(&(name.len() as u16).to_be_bytes()).unwrap();
    gzip.write_all(name.as_bytes()).unwrap();
    gzip.write_all(b"\0\0").unwrap();
    gzip.finish().unwrap()
}

#[test]
fn empty_and_unlaunched_libraries_stay_untouched() {
    let temp = tempfile::tempdir().unwrap();
    let root = &temp.path().join("absent");
    assert!(list(root, &[]).unwrap().is_empty());
    refresh(root, &[]).unwrap();
    assert!(!root.exists());
    let rows = [instance(root, Loader::Vanilla)];
    assert!(list(root, &rows).unwrap().is_empty());
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    assert!(!root.join("games").exists());
    let journal = root.join(".games-relocation.json");
    fs::write(&journal, b"pending").unwrap();
    assert!(list(root, &rows).is_err());
    assert_eq!(fs::read(journal).unwrap(), b"pending");
}

#[test]
fn rotating_level_metadata_preserves_explicit_ownership() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let rows = [
        instance(root, Loader::Fabric("0.20.1".into())),
        instance(root, Loader::Vanilla),
    ];
    let save = save(root, &rows[0], "Valley");
    let id = list(root, &rows).unwrap().remove(0).id;
    configure(root, &id, true, Some(rows[1].id.clone())).unwrap();
    let level = save.join("level.dat");
    let old = save.join("level.dat_old");
    fs::rename(&level, &old).unwrap();
    refresh(root, &rows).unwrap();
    fs::rename(old, level).unwrap();
    let row = list(root, &rows).unwrap().remove(0);
    assert!(row.independent);
    assert_eq!(row.default_instance.as_ref(), Some(&rows[1].id));
}

#[test]
fn same_names_do_not_merge_and_only_native_saves_are_listed() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let rows = [
        instance(root, Loader::Vanilla),
        instance(root, Loader::Fabric("0.20.1".into())),
    ];
    let first = save(root, &rows[0], "Valley");
    let second = save(root, &rows[1], "Valley");
    let backup = game(root, &rows[0]).join("backups/Valley");
    fs::create_dir_all(&backup).unwrap();
    fs::write(backup.join("level.dat"), b"backup").unwrap();
    fs::create_dir(first.parent().unwrap().join("empty")).unwrap();
    fs::write(first.join("icon.png"), b"local").unwrap();
    fs::write(second.join("level.dat"), level("Valley")).unwrap();
    let entries = list(root, &rows).unwrap();
    assert_eq!(entries.len(), 2);
    let a = entries
        .iter()
        .find(|e| e.instance_id == rows[0].id)
        .unwrap();
    let b = entries
        .iter()
        .find(|e| e.instance_id == rows[1].id)
        .unwrap();
    assert_ne!(a.id, b.id);
    assert_eq!(a.name, "Valley");
    assert_eq!(b.name, a.name);
    assert!(a.independent && !b.independent);
    assert_eq!(
        a.icon.as_deref().map(Path::new),
        Some(first.join("icon.png").as_path())
    );
    assert!(b.icon.is_none());
    assert!(
        entries
            .iter()
            .all(|e| e.last_instance.is_none() && e.default_instance.is_none())
    );
    assert!(!root.join(INDEX).exists());
    assert!(!root.join(".world-index.lock").exists());
}

#[test]
fn only_explicit_choices_survive_environment_changes_and_success_is_separate() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let rows = [
        instance(root, Loader::Vanilla),
        instance(root, Loader::Vanilla),
    ];
    let path = save(root, &rows[0], "Save");
    refresh(root, &rows).unwrap();
    let mods = game(root, &rows[0]).join("mods");
    fs::create_dir(&mods).unwrap();
    fs::write(mods.join("unknown.jar"), b"unknown").unwrap();
    let world = list(root, &rows).unwrap().remove(0);
    assert!(!world.independent);
    let other = &rows[1].id;
    assert!(configure(root, &world.id, false, Some(other.clone())).is_err());
    assert!(configure(root, &world.id, true, Some("../other".into())).is_err());
    assert!(record_opened(root, &world.id, other).is_err());
    configure(root, &world.id, true, Some(other.clone())).unwrap();
    let configured = list(root, &rows).unwrap().remove(0);
    assert!(configured.independent);
    assert_eq!(configured.default_instance.as_ref(), Some(other));
    assert_eq!(configured.last_instance, None);
    record_opened(root, &world.id, other).unwrap();
    refresh(root, &rows[..1]).unwrap();
    assert_eq!(
        list(root, &rows).unwrap()[0].last_instance.as_ref(),
        Some(other)
    );
    let filtered = list(root, &rows[..1]).unwrap().remove(0);
    assert_eq!(
        (filtered.default_instance, filtered.last_instance),
        (None, None)
    );
    configure(root, &world.id, false, None).unwrap();
    fs::remove_file(mods.join("unknown.jar")).unwrap();
    let private = list(root, &rows).unwrap().remove(0);
    assert!(!private.independent);
    assert_eq!(
        (private.default_instance, private.last_instance),
        (None, None)
    );
    configure(root, &world.id, true, None).unwrap();
    let reset = list(root, &rows).unwrap().remove(0);
    assert_eq!((reset.default_instance, reset.last_instance), (None, None));
    assert_eq!(fs::read(path.join("level.dat")).unwrap(), b"damaged nbt");
    assert!(!path.join("session.lock").exists());
    assert!(!game(root, &rows[0]).join("runtime.lock").exists());
    assert!(!game(root, &rows[1]).exists());
}

#[test]
fn directory_moves_keep_choices_but_replacements_cannot_inherit_them() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let rows = [
        instance(root, Loader::Vanilla),
        instance(root, Loader::Vanilla),
    ];
    let source = save(root, &rows[0], "Old");
    let id = list(root, &rows).unwrap().remove(0).id;
    configure(root, &id, false, None).unwrap();
    let moved = game(root, &rows[1]).join("saves/New");
    fs::create_dir_all(moved.parent().unwrap()).unwrap();
    fs::rename(&source, &moved).unwrap();
    let relocated = list(root, &rows).unwrap().remove(0);
    assert_eq!(relocated.id, id);
    assert_eq!(relocated.name, "New");
    assert_eq!(relocated.instance_id, rows[1].id);
    assert!(!relocated.independent);
    refresh(root, &rows).unwrap();
    fs::rename(&moved, root.join("parked")).unwrap();
    save(root, &rows[1], "New");
    let replacement = list(root, &rows).unwrap().remove(0);
    assert_ne!(replacement.id, id);
    assert!(replacement.independent);
    assert!(configure(root, &id, false, None).is_err());
    refresh(root, &rows).unwrap();
    assert!(!load(root).unwrap().contains_key(&id));
}

#[test]
fn persistent_stamps_skip_unchanged_nbt_and_detect_atomic_resave_with_old_mtime() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let rows = [instance(root, Loader::Vanilla)];
    let path = save(root, &rows[0], "One");
    save(root, &rows[0], "Two");
    let data = path.join("level.dat");
    fs::write(&data, level("Lake")).unwrap();
    let mtime = data.metadata().unwrap().modified().unwrap();
    refresh(root, &rows).unwrap();
    scan::DECODES.set(0);
    let entries = list(root, &rows).unwrap();
    let lake = entries.iter().find(|e| e.name == "Lake").unwrap();
    assert_eq!(scan::DECODES.get(), 0);
    let staged = path.join("new.dat");
    fs::write(&staged, level("Hill")).unwrap();
    File::options()
        .write(true)
        .open(&staged)
        .unwrap()
        .set_modified(mtime)
        .unwrap();
    fs::rename(staged, data).unwrap();
    let entries = list(root, &rows).unwrap();
    let hill = entries.iter().find(|e| e.name == "Hill").unwrap();
    assert_eq!(hill.id, lake.id);
    assert_eq!(hill.modified, lake.modified);
    assert_eq!(scan::DECODES.get(), 1);
}

#[test]
fn bad_source_is_isolated_without_erasing_its_ownership() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let rows = [
        instance(root, Loader::Vanilla),
        instance(root, Loader::Vanilla),
    ];
    let bad = save(root, &rows[0], "Offline");
    let id = list(root, &rows).unwrap().remove(0).id;
    configure(root, &id, false, None).unwrap();
    save(root, &rows[1], "Healthy");
    let saves = bad.parent().unwrap();
    let parked = root.join("offline");
    fs::rename(saves, &parked).unwrap();
    fs::write(saves, b"not a directory").unwrap();
    refresh(root, &rows).unwrap();
    let entries = list(root, &rows).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, "Healthy");
    fs::remove_file(saves).unwrap();
    fs::rename(parked, saves).unwrap();
    assert!(
        !list(root, &rows)
            .unwrap()
            .iter()
            .find(|e| e.id == id)
            .unwrap()
            .independent
    );
}

#[cfg(unix)]
#[test]
fn aliases_and_external_links_never_become_additional_worlds_or_icons() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let rows = [
        instance(root, Loader::Vanilla),
        instance(root, Loader::Vanilla),
    ];
    let world = save(root, &rows[0], "Real");
    let saves = world.parent().unwrap();
    symlink(&world, saves.join("Alias")).unwrap();
    symlink(game(root, &rows[0]), game(root, &rows[1])).unwrap();
    let outside = root.join("unrelated");
    fs::write(&outside, b"untouched").unwrap();
    symlink(&outside, world.join("icon.png")).unwrap();
    fs::create_dir(saves.join("External")).unwrap();
    symlink(&outside, saves.join("External/level.dat")).unwrap();
    let entries = list(root, &rows).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].folder, "Real");
    assert!(entries[0].icon.is_none());
    symlink(&outside, root.join(INDEX)).unwrap();
    assert!(configure(root, &entries[0].id, false, None).is_err());
    assert_eq!(fs::read(outside).unwrap(), b"untouched");
}

#[test]
fn running_game_or_locked_world_blocks_publication_but_not_discovery() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let rows = [instance(root, Loader::Vanilla)];
    let world = save(root, &rows[0], "Busy");
    refresh(root, &rows).unwrap();
    let original = fs::read(root.join(INDEX)).unwrap();
    for path in [
        game(root, &rows[0]).join("runtime.lock"),
        world.join("session.lock"),
    ] {
        let busy = File::create_new(path).unwrap();
        busy.try_lock().unwrap();
        let id = list(root, &rows).unwrap().remove(0).id;
        assert!(configure(root, &id, false, None).is_err());
        assert!(refresh(root, &rows).is_err());
        assert_eq!(fs::read(root.join(INDEX)).unwrap(), original);
        drop(busy);
    }
    let id = list(root, &rows).unwrap().remove(0).id;
    configure(root, &id, false, None).unwrap();
    assert!(!list(root, &rows).unwrap()[0].independent);
}

#[test]
fn malformed_index_is_not_overwritten_or_used_to_manufacture_entries() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let rows = [instance(root, Loader::Vanilla)];
    save(root, &rows[0], "Keep");
    let id = list(root, &rows).unwrap().remove(0).id;
    let path = root.join(INDEX);
    for bad in [
        "{",
        r#"{"version":2,"worlds":[]}"#,
        r#"{"version":1,"worlds":[{}]}"#,
    ] {
        fs::write(&path, bad).unwrap();
        assert!(list(root, &rows).is_err());
        assert!(refresh(root, &rows).is_err());
        assert!(configure(root, &id, false, None).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), bad);
    }
}

#[test]
fn configured_storage_is_discovered_without_recreating_the_default_tree() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let rows = [instance(root, Loader::Vanilla)];
    save(root, &rows[0], "Moving");
    let id = list(root, &rows).unwrap().remove(0).id;
    configure(root, &id, false, None).unwrap();
    let relocated = root.join("other-games");
    preferences::save(
        root,
        preferences::Preferences {
            games: relocated.to_str().unwrap().to_owned(),
            ..Default::default()
        },
    )
    .unwrap();
    let entry = list(root, &rows).unwrap().remove(0);
    assert_eq!(entry.id, id);
    assert!(!entry.independent);
    assert!(!root.join("games").exists());
}
