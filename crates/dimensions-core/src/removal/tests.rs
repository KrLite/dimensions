use super::*;
use crate::{library::Loader, runtime};
use flate2::{Compression, write::GzEncoder};
use std::io::Write;

fn create(root: &Path, loader: Loader) -> String {
    library::create(
        &root.join("instances"),
        "Local".into(),
        "1.21.11".into(),
        loader,
    )
    .unwrap()
    .id
}

fn archive(root: &Path, id: &str, value: bool) {
    library::batch_archive(&root.join("instances"), &[id.into()], value).unwrap();
}

fn record(root: &Path, id: &str) -> PathBuf {
    root.join("instances").join(format!("{id}.json"))
}

fn save(root: &Path, id: &str, folder: &str) -> PathBuf {
    let path = games(root).unwrap().join(id).join("saves").join(folder);
    fs::create_dir_all(path.join("region/empty")).unwrap();
    fs::write(path.join("region/r.0.0.mca"), b"original").unwrap();
    let mut gzip = GzEncoder::new(
        File::create(path.join("level.dat")).unwrap(),
        Compression::fast(),
    );
    gzip.write_all(b"\x0a\0\0\x0a\0\x04Data\x08\0\x09LevelName\0\x05River\0\0")
        .unwrap();
    gzip.finish().unwrap();
    path
}

fn entries(root: &Path) -> Vec<world_index::Entry> {
    world_index::list(root, &library::list(&root.join("instances")).unwrap()).unwrap()
}

fn apply(root: &Path, plan: &Preview, private: &[String]) -> Result<(), String> {
    delete(
        root,
        &plan.instance_id,
        plan.target.as_deref(),
        &plan.fingerprint,
        private,
    )
}

fn legacy(root: &Path, plan: &Preview, private: &[String]) -> Receipt {
    confirm(
        root,
        &plan.instance_id,
        plan.target.as_deref(),
        &plan.fingerprint,
        private,
    )
    .unwrap()
}

#[test]
fn delete_erases_the_record_game_and_backups_but_keeps_verified_copies() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    let target = create(root, Loader::Vanilla);
    save(root, &id, "River");
    save(root, &id, "Private");
    let private = entries(root)
        .into_iter()
        .find(|w| w.folder == "Private")
        .unwrap();
    world_index::configure(root, &private.id, false, None).unwrap();
    let games = games(root).unwrap();
    let game = games.join(&id);
    fs::create_dir_all(game.join("backups/old")).unwrap();
    fs::write(game.join("backups/old/level.dat"), b"damaged backup").unwrap();
    fs::write(game.join("options.txt"), b"settings").unwrap();
    let other = save(root, &target, "River");
    fs::write(other.join("region/r.0.0.mca"), b"other").unwrap();
    archive(root, &id, true);
    let plan = preview(root, &id, Some(&target)).unwrap();
    assert!(apply(root, &plan, &[]).is_err());
    assert!(record(root, &id).exists() && game.join("backups/old/level.dat").is_file());
    apply(root, &plan, &[private.id]).unwrap();

    assert!(!record(root, &id).exists());
    assert!(
        fs::read_dir(&games)
            .unwrap()
            .all(|entry| entry.unwrap().file_name() == target.as_str())
    );
    assert!(
        fs::read_dir(root.join("instances/.removed"))
            .unwrap()
            .next()
            .is_none()
    );
    assert!(removed(root).unwrap().is_empty());
    assert_eq!(fs::read(other.join("region/r.0.0.mca")).unwrap(), b"other");
    let active = entries(root);
    assert_eq!(active.len(), 2);
    let copy = active.iter().find(|w| w.folder == "River (2)").unwrap();
    assert!(copy.independent && copy.default_instance.as_ref() == Some(&target));
    assert!(plan.worlds.iter().all(|w| w.id != copy.id));
    assert_eq!(
        fs::read(other.with_file_name(&copy.folder).join("region/r.0.0.mca")).unwrap(),
        b"original"
    );
}

#[test]
fn deleting_an_unlaunched_instance_leaves_legacy_removals_recoverable() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let old = create(root, Loader::Vanilla);
    archive(root, &old, true);
    let held = legacy(root, &preview(root, &old, None).unwrap(), &[]);
    let id = create(root, Loader::Vanilla);
    archive(root, &id, true);
    apply(root, &preview(root, &id, None).unwrap(), &[]).unwrap();
    assert!(!record(root, &id).exists() && !root.join("games").exists());
    assert_eq!(removed(root).unwrap(), std::slice::from_ref(&held));
    restore(root, &held.removal_id).unwrap();
    assert!(instance(root, &old, true).is_ok());
    assert!(!record(root, &id).exists());
}

#[test]
fn interrupted_erase_is_never_offered_for_restore_or_archive_migration() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Fabric("0.20.1".into()));
    save(root, &id, "River");
    archive(root, &id, true);
    let plan = preview(root, &id, None).unwrap();
    let held = legacy(root, &plan, std::slice::from_ref(&plan.worlds[0].id));
    assert_eq!(removed(root).unwrap(), std::slice::from_ref(&held));
    let dir = root.join("instances/.removed").join(&held.removal_id);
    let retired = quarantine::commit(&dir, &held.removal_id).unwrap();
    let hidden = games(root)
        .unwrap()
        .join(format!(".removed-{}", held.removal_id));
    fs::remove_file(hidden.join("saves/River/level.dat")).unwrap();

    assert!(removed(root).unwrap().is_empty());
    assert!(restore(root, &held.removal_id).is_err());
    assert_eq!(merge_archive(root).unwrap(), (false, vec![]));
    assert!(!record(root, &id).exists() && !games(root).unwrap().join(&id).exists());
    assert!(retired.join("receipt.json").is_file());
    assert_eq!(
        fs::read(hidden.join("saves/River/region/r.0.0.mca")).unwrap(),
        b"original"
    );
}

#[test]
fn replacing_even_an_empty_game_invalidates_the_review() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    let game = games(root).unwrap().join(&id);
    fs::create_dir_all(&game).unwrap();
    archive(root, &id, true);
    let plan = preview(root, &id, None).unwrap();
    fs::rename(&game, root.join("original")).unwrap();
    fs::create_dir(&game).unwrap();
    assert!(apply(root, &plan, &[]).is_err());
    assert!(record(root, &id).is_file() && game.is_dir());
}

#[test]
fn mixed_ownership_collision_and_restore_preserve_the_entire_original_and_later_play() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let fabric = Loader::Fabric("0.20.1".into());
    let id = create(root, fabric.clone());
    let other = create(root, fabric);
    let original = save(root, &id, "Valley");
    let private = save(root, &id, "Mine");
    let game = root.join("games").join(&id);
    let old = save(root, &other, "Valley");
    fs::write(old.join("unique"), b"existing").unwrap();
    fs::write(original.join("session.lock"), b"stale").unwrap();
    fs::write(original.join("region/session.lock"), b"mod data").unwrap();
    fs::create_dir_all(game.join("backups/old")).unwrap();
    fs::write(game.join("backups/old/level.dat"), b"even damaged backups").unwrap();
    fs::write(game.join("backups/version.zip"), b"config").unwrap();
    fs::write(game.join("options.txt"), b"settings").unwrap();
    let source = entries(root)
        .into_iter()
        .find(|w| w.instance_id == id && w.folder == "Valley")
        .unwrap();
    assert!(!source.independent);
    world_index::configure(root, &source.id, true, Some(id.clone())).unwrap();
    archive(root, &id, true);
    let raw = fs::read(record(root, &id)).unwrap();
    let initial = preview(root, &id, None).unwrap();
    assert_eq!(initial.worlds.len(), 2);
    let mine = &initial.worlds[0];
    assert_eq!(mine.folder, "Mine");
    assert!(!mine.independent);
    assert_eq!(initial.worlds[1].id, source.id);
    assert!(initial.worlds[1].independent);
    assert_eq!(initial.worlds[1].name, "River");
    let consent = std::slice::from_ref(&mine.id);
    assert!(apply(root, &initial, consent).is_err());
    let plan = preview(root, &id, Some(&other)).unwrap();
    assert!(apply(root, &plan, &[]).is_err());
    assert!(apply(root, &plan, std::slice::from_ref(&source.id)).is_err());
    assert!(delete(root, &id, Some(&other), &initial.fingerprint, consent).is_err());
    assert_eq!(entries(root).len(), 1);
    let receipt = legacy(root, &plan, consent);
    assert_eq!(receipt.copies.len(), 1);
    let copy = &receipt.copies[0];
    assert_eq!(copy.source_id, source.id);
    assert_ne!(copy.id, source.id);
    assert_eq!(copy.folder, "Valley (2)");
    assert!(!game.exists() && !record(root, &id).exists());
    assert_eq!(removed(root).unwrap(), std::slice::from_ref(&receipt));
    let rows = library::list(&root.join("instances")).unwrap();
    assert_eq!(rows.len(), 1);
    world_index::refresh(root, &rows).unwrap();
    let active = entries(root);
    assert_eq!(active.len(), 2);
    let migrated = active.iter().find(|w| w.id == copy.id).unwrap();
    assert!(migrated.independent);
    assert_eq!(migrated.default_instance.as_ref(), Some(&other));
    assert_eq!(migrated.last_instance, None);
    let new = old.with_file_name(&copy.folder);
    assert_eq!(fs::read(old.join("unique")).unwrap(), b"existing");
    assert_eq!(fs::read(new.join("region/r.0.0.mca")).unwrap(), b"original");
    assert_eq!(
        fs::read(new.join("region/session.lock")).unwrap(),
        b"mod data"
    );
    assert!(new.join("region/empty").is_dir() && !new.join("session.lock").exists());
    fs::write(new.join("region/r.0.0.mca"), b"later play").unwrap();
    assert_eq!(restore(root, &receipt.removal_id).unwrap(), receipt);
    assert!(removed(root).unwrap().is_empty());
    assert!(restore(root, &receipt.removal_id).is_err());
    assert_eq!(fs::read(record(root, &id)).unwrap(), raw);
    assert_eq!(
        fs::read(game.join("backups/version.zip")).unwrap(),
        b"config"
    );
    assert_eq!(
        fs::read(game.join("backups/old/level.dat")).unwrap(),
        b"even damaged backups"
    );
    assert_eq!(fs::read(game.join("options.txt")).unwrap(), b"settings");
    assert_eq!(fs::read(original.join("session.lock")).unwrap(), b"stale");
    for world in [original, private] {
        assert_eq!(
            fs::read(world.join("region/r.0.0.mca")).unwrap(),
            b"original"
        );
    }
    assert_eq!(
        fs::read(new.join("region/r.0.0.mca")).unwrap(),
        b"later play"
    );
    archive(root, &id, false);
    assert!(
        entries(root)
            .iter()
            .any(|e| e.id == source.id && e.independent)
    );
}

#[test]
fn preview_and_deletion_leave_interrupted_projections_and_mod_changes_alone() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let id = create(root, Loader::Fabric("0.20.1".into()));
    let dir = runtime::game_dir(root, &id).unwrap();
    archive(root, &id, true);
    let plan = preview(root, &id, None).unwrap();
    for marker in [".dimensions-active-run.json", ".dimensions-mod-intent.json"] {
        let journal = dir.join(marker);
        fs::write(&journal, b"{pending").unwrap();
        assert!(preview(root, &id, None).is_err());
        assert!(apply(root, &plan, &[]).is_err());
        assert_eq!(fs::read(&journal).unwrap(), b"{pending");
        fs::remove_file(journal).unwrap();
    }
    assert!(!dir.join(".mods.lock").exists());
    assert!(record(root, &id).is_file());
}

#[test]
fn active_legacy_archived_target_and_busy_games_are_rejected() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    let target = create(root, Loader::Vanilla);
    let dev = create(root, Loader::Vanilla);
    let markers = root.join("development");
    fs::create_dir(&markers).unwrap();
    fs::write(
        markers.join(format!("{dev}.json")),
        b"corrupt legacy marker",
    )
    .unwrap();
    let world = save(root, &id, "Play");
    assert!(preview(root, &id, None).is_err());
    archive(root, &id, true);
    assert!(preview(root, &id, Some(&dev)).is_err());
    assert!(
        library::batch_archive(&root.join("instances"), std::slice::from_ref(&dev), true).is_err()
    );
    assert!(preview(root, &dev, None).is_err());
    assert_eq!(
        fs::read(markers.join(format!("{dev}.json"))).unwrap(),
        b"corrupt legacy marker"
    );
    assert!(preview(root, &id, Some(&id)).is_err());
    archive(root, &target, true);
    assert!(preview(root, &id, Some(&target)).is_err());
    archive(root, &target, false);
    let dest = runtime::game_dir(root, &target).unwrap();
    let session = world.join("session.lock");
    fs::write(&session, b"stale").unwrap();
    let plan = preview(root, &id, Some(&target)).unwrap();
    for lock in [
        runtime::lock(&root.join("games").join(&id)).unwrap(),
        runtime::lock(&dest).unwrap(),
    ] {
        assert!(preview(root, &id, Some(&target)).is_err());
        assert!(apply(root, &plan, &[]).is_err());
        drop(lock);
    }
    let busy = File::open(session).unwrap();
    busy.try_lock().unwrap();
    assert!(apply(root, &plan, &[]).is_err());
    drop(busy);
    let shared = File::open(root.join("storage.lock")).unwrap();
    shared.try_lock_shared().unwrap();
    assert!(apply(root, &plan, &[]).is_err());
    drop(shared);
    fs::create_dir(root.join("sessions")).unwrap();
    fs::write(
        root.join("sessions").join(format!("{id}.json")),
        b"unknown owner",
    )
    .unwrap();
    assert!(preview(root, &id, Some(&target)).is_err());
    assert!(!dest.join("saves").exists());
    assert!(record(root, &id).is_file() && world.is_dir());
}

#[test]
fn consent_cannot_follow_changes_to_ownership_content_or_the_set_of_worlds() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    let other = create(root, Loader::Vanilla);
    let world = save(root, &id, "One");
    archive(root, &id, true);
    let plan = preview(root, &id, Some(&other)).unwrap();
    archive(root, &id, false);
    let first = &plan.worlds[0].id;
    world_index::configure(root, first, false, None).unwrap();
    archive(root, &id, true);
    let consent = std::slice::from_ref(first);
    assert!(apply(root, &plan, consent).is_err());
    let plan = preview(root, &id, None).unwrap();
    fs::write(world.join("region/r.0.0.mca"), b"modified").unwrap();
    assert!(apply(root, &plan, consent).is_err());
    let plan = preview(root, &id, None).unwrap();
    let extra = save(root, &id, "New");
    assert!(apply(root, &plan, consent).is_err());
    assert!(record(root, &id).exists() && extra.join("level.dat").is_file());
    assert_eq!(
        fs::read(world.join("region/r.0.0.mca")).unwrap(),
        b"modified"
    );
    assert!(!root.join("games").join(other).exists());
}

#[test]
fn inventory_fails_closed_for_damaged_unindexed_and_unexpected_saves() {
    for kind in [
        "nbt",
        "truncated",
        "missing",
        "loose",
        "mod",
        "index",
        "pending",
    ] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let id = create(root, Loader::Vanilla);
        let world = save(root, &id, "River");
        archive(root, &id, true);
        let game = root.join("games").join(&id);
        match kind {
            "nbt" => fs::write(world.join("level.dat"), b"not nbt").unwrap(),
            "truncated" => {
                let mut zip = GzEncoder::new(Vec::new(), Compression::fast());
                zip.write_all(b"\x0a\0\0\x0a\0\x04Data\x08\0\x09LevelName\0\x05River\0")
                    .unwrap();
                fs::write(world.join("level.dat"), zip.finish().unwrap()).unwrap();
            }
            "missing" => fs::create_dir(game.join("saves/unknown")).unwrap(),
            "loose" => fs::write(game.join("saves/unknown"), b"data").unwrap(),
            "mod" => {
                fs::create_dir_all(game.join("custom/dimension")).unwrap();
                fs::write(game.join("custom/dimension/level.dat_old"), b"unknown").unwrap();
            }
            "index" => fs::write(root.join("world-index.json"), b"damaged").unwrap(),
            _ => fs::write(root.join(".games-relocation.json"), b"pending").unwrap(),
        }
        assert!(preview(root, &id, None).is_err(), "{kind}");
        assert_eq!(
            fs::read(world.join("region/r.0.0.mca")).unwrap(),
            b"original"
        );
        assert!(record(root, &id).is_file());
    }
}

#[test]
fn failed_backup_copy_or_index_publication_keeps_the_original() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    let target = create(root, Loader::Vanilla);
    let world = save(root, &id, "Play");
    let game = root.join("games").join(&id);
    let dest = runtime::game_dir(root, &target).unwrap();
    fs::write(game.join("backups"), b"old backups").unwrap();
    assert!(worlds::copy(&game, "Play", &game, "backup").is_err());
    archive(root, &id, true);
    let raw = fs::read(record(root, &id)).unwrap();
    let plan = preview(root, &id, Some(&target)).unwrap();
    fs::write(dest.join("saves"), b"obstruction").unwrap();
    assert!(apply(root, &plan, &[]).is_err());
    assert_eq!(fs::read(dest.join("saves")).unwrap(), b"obstruction");
    fs::rename(dest.join("saves"), dest.join("saved")).unwrap();
    fs::create_dir(root.join(".world-index.lock")).unwrap();
    assert!(apply(root, &plan, &[]).is_err());
    assert_eq!(
        fs::read(dest.join("saves/Play/region/r.0.0.mca")).unwrap(),
        b"original"
    );
    assert_eq!(fs::read(game.join("backups")).unwrap(), b"old backups");
    assert_eq!(
        fs::read(world.join("region/r.0.0.mca")).unwrap(),
        b"original"
    );
    assert_eq!(fs::read(record(root, &id)).unwrap(), raw);
    assert!(removed(root).unwrap().is_empty());

    let published = entries(root).pop().unwrap();
    fs::remove_dir(root.join(".world-index.lock")).unwrap();
    let retry = preview(root, &id, Some(&target)).unwrap();
    apply(root, &retry, &[]).unwrap();
    let active = entries(root);
    assert_eq!(active.len(), 1);
    assert_eq!(active[0].id, published.id);
    assert_eq!(active[0].folder, "Play");
    assert_eq!(active[0].default_instance.as_ref(), Some(&target));
    assert_eq!(fs::read_dir(dest.join("saves")).unwrap().count(), 1);
    assert!(removed(root).unwrap().is_empty());
}

#[test]
fn retry_preserves_later_play_and_rejects_identical_replacements() {
    for replace in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let id = create(root, Loader::Vanilla);
        let target = create(root, Loader::Vanilla);
        let original = save(root, &id, "Play");
        archive(root, &id, true);
        let plan = preview(root, &id, Some(&target)).unwrap();
        let lock = root.join(".world-index.lock");
        fs::create_dir(&lock).unwrap();
        assert!(apply(root, &plan, &[]).is_err());
        fs::remove_dir(lock).unwrap();
        let saves = root.join("games").join(&target).join("saves");
        let copy = saves.join("Play");
        let region = copy.join("region/r.0.0.mca");
        if replace {
            fs::rename(&copy, root.join("moved")).unwrap();
            save(root, &target, "Play");
        } else {
            fs::write(&region, b"modified").unwrap();
        }
        let before = entries(root);
        assert!(apply(root, &plan, &[]).is_err());
        assert_eq!(entries(root), before);
        assert_eq!(fs::read_dir(&saves).unwrap().count(), 1);
        assert_eq!(
            fs::read(region).unwrap(),
            if replace { b"original" } else { b"modified" }
        );
        assert_eq!(
            fs::read(original.join("region/r.0.0.mca")).unwrap(),
            b"original"
        );
        assert!(record(root, &id).is_file() && removed(root).unwrap().is_empty());
    }
}

#[test]
fn retry_after_failed_quarantine_does_not_reset_later_ownership() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    let target = create(root, Loader::Vanilla);
    save(root, &id, "Play");
    archive(root, &id, true);
    let plan = preview(root, &id, Some(&target)).unwrap();
    let bin = root.join("instances/.removed");
    fs::write(&bin, b"obstruction").unwrap();
    assert!(apply(root, &plan, &[]).is_err());
    fs::remove_file(bin).unwrap();
    let copy = entries(root).pop().unwrap();
    assert_eq!(copy.default_instance.as_ref(), Some(&target));
    world_index::configure(root, &copy.id, false, None).unwrap();
    assert!(apply(root, &plan, &[]).is_err());
    let current = entries(root);
    assert_eq!(current.len(), 1);
    assert!(!current[0].independent && current[0].default_instance.is_none());
    assert!(record(root, &id).is_file());
    world_index::configure(root, &copy.id, true, Some(target)).unwrap();
    apply(root, &plan, &[]).unwrap();
    assert_eq!(entries(root).pop().unwrap().id, copy.id);
}

#[test]
fn retry_resumes_each_copy_across_publication_and_name_collisions() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    let target = create(root, Loader::Fabric("0.20.1".into()));
    save(root, &id, "One");
    save(root, &id, "Two");
    save(root, &target, "One");
    save(root, &target, "One (2)");
    archive(root, &id, true);
    let plan = preview(root, &id, Some(&target)).unwrap();
    let lock = root.join(".world-index.lock");
    fs::create_dir(&lock).unwrap();
    assert!(apply(root, &plan, &[]).is_err());
    fs::remove_dir(lock).unwrap();
    let dest = root.join("games").join(&target);
    let saves = dest.join("saves");
    let first = quarantine::directory_id(&saves.join("One (3)"))
        .unwrap()
        .unwrap();
    let second = quarantine::directory_id(&saves.join("Two"))
        .unwrap()
        .unwrap();
    // Simulate interruption after journaling the second world but before its rename.
    let stage = dest.join(format!(".removal-{}", plan.worlds[1].id));
    fs::rename(saves.join("Two"), stage.join("saves/Two")).unwrap();
    apply(root, &plan, &[]).unwrap();
    assert_eq!(
        quarantine::directory_id(&saves.join("One (3)")).unwrap(),
        Some(first)
    );
    assert_eq!(
        quarantine::directory_id(&saves.join("Two")).unwrap(),
        Some(second)
    );
    assert_eq!(entries(root).len(), 4);
    assert!(!stage.exists());
}

#[test]
fn verification_rejects_equal_length_corruption_and_extra_files() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    let a = save(root, &id, "A");
    let b = save(root, &id, "B");
    let (_, stamp) = scan::verify_copy(&a, &b).unwrap();
    fs::write(b.join("region/r.0.0.mca"), b"modified").unwrap();
    assert!(scan::verify_copy(&a, &b).is_err());
    assert!(!scan::unchanged(&b, stamp).unwrap());
    fs::write(b.join("region/r.0.0.mca"), b"original").unwrap();
    fs::create_dir(b.join("extra")).unwrap();
    assert!(scan::verify_copy(&a, &b).is_err());
}

#[test]
fn a_save_arriving_at_rename_rolls_back_both_moves() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    let game = runtime::game_dir(root, &id).unwrap();
    archive(root, &id, true);
    let before = review(root, &root.join("games"), &id, None).unwrap();
    let late = save(root, &id, "Late");
    assert!(
        quarantine::store(
            root,
            &root.join("games"),
            before,
            vec![],
            quarantine::Disposition::Delete
        )
        .is_err()
    );
    assert!(game.is_dir() && record(root, &id).is_file());
    assert_eq!(
        fs::read(late.join("region/r.0.0.mca")).unwrap(),
        b"original"
    );
    assert!(removed(root).unwrap().is_empty());
}

#[test]
fn permanent_deletion_rechecks_and_removes_only_the_reviewed_cover() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    let other = create(root, Loader::Vanilla);
    let covers = root.join("covers");
    fs::create_dir(&covers).unwrap();
    fs::write(covers.join(&id), b"first").unwrap();
    fs::write(covers.join(&other), b"keep").unwrap();
    archive(root, &id, true);
    let plan = preview(root, &id, None).unwrap();
    fs::write(covers.join(&id), b"replacement").unwrap();
    assert!(delete(root, &id, None, &plan.fingerprint, &[]).is_err());
    assert_eq!(fs::read(covers.join(&id)).unwrap(), b"replacement");
    let plan = preview(root, &id, None).unwrap();
    delete(root, &id, None, &plan.fingerprint, &[]).unwrap();
    assert!(!covers.join(&id).exists());
    assert_eq!(fs::read(covers.join(&other)).unwrap(), b"keep");
}

#[test]
fn merge_archive_isolates_conflicts_and_retries_without_reactivating_instances() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    assert_eq!(merge_archive(root).unwrap(), (false, vec![]));
    assert!(!root.join("storage.lock").exists());
    let held = |with_save| {
        let id = create(root, Loader::Fabric("0.20.1".into()));
        if with_save {
            save(root, &id, "Valley");
        }
        archive(root, &id, true);
        let plan = preview(root, &id, None).unwrap();
        let private = plan.worlds.iter().map(|w| w.id.clone()).collect::<Vec<_>>();
        legacy(root, &plan, &private)
    };
    let regular = held(true);
    let metadata = held(false);
    let conflict = held(true);
    let broken = held(false);
    let receipt = root
        .join("instances/.removed")
        .join(&broken.removal_id)
        .join("receipt.json");
    let original = fs::read(&receipt).unwrap();
    fs::write(&receipt, b"broken").unwrap();
    let occupied = games(root).unwrap().join(&conflict.preview.instance_id);
    fs::create_dir(&occupied).unwrap();
    fs::write(occupied.join("keep"), b"new").unwrap();
    let (changed, blocked) = merge_archive(root).unwrap();
    assert!(changed);
    assert_eq!(
        blocked,
        [&broken.removal_id, &conflict.preview.name].map(String::as_str)
    );
    assert_eq!(fs::read(&receipt).unwrap(), b"broken");
    assert_eq!(fs::read(occupied.join("keep")).unwrap(), b"new");
    assert!(instance(root, &metadata.preview.instance_id, true).is_ok());
    let region = |entry: &Receipt| {
        games(root)
            .unwrap()
            .join(&entry.preview.instance_id)
            .join("saves/Valley/region/r.0.0.mca")
    };
    assert_eq!(fs::read(region(&regular)).unwrap(), b"original");
    fs::write(region(&regular), b"later").unwrap();
    fs::rename(&occupied, root.join("other")).unwrap();
    fs::write(receipt, original).unwrap();
    assert_eq!(merge_archive(root).unwrap(), (true, vec![]));
    assert_eq!(merge_archive(root).unwrap(), (false, vec![]));
    assert_eq!(fs::read(region(&regular)).unwrap(), b"later");
    assert_eq!(fs::read(region(&conflict)).unwrap(), b"original");
    let rows = library::list(&root.join("instances")).unwrap();
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|row| row.archived));
}

#[test]
fn metadata_only_restore_does_not_create_games_or_overwrite_an_existing_record() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    archive(root, &id, true);
    let plan = preview(root, &id, None).unwrap();
    assert!(plan.worlds.is_empty());
    assert!(!root.join("storage.lock").exists());
    let r = legacy(root, &plan, &[]);
    let live = record(root, &id);
    fs::write(&live, b"new record").unwrap();
    assert!(restore(root, &r.removal_id).is_err());
    assert_eq!(fs::read(&live).unwrap(), b"new record");
    fs::rename(&live, root.join("other")).unwrap();
    restore(root, &r.removal_id).unwrap();
    assert!(instance(root, &id, true).is_ok());
    assert!(!root.join("games").exists());
    assert!(restore(root, "../outside").is_err());
}

#[test]
fn interrupted_restore_on_relocated_storage_only_accepts_the_original_directory() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Fabric("0.20.1".into()));
    save(root, &id, "Mine");
    archive(root, &id, true);
    let plan = preview(root, &id, None).unwrap();
    let r = legacy(root, &plan, std::slice::from_ref(&plan.worlds[0].id));
    assert!(r.copies.is_empty());
    let new = root.join("relocated");
    preferences::save(
        root,
        preferences::Preferences {
            games: new.to_str().unwrap().into(),
            ..Default::default()
        },
    )
    .unwrap();
    let live = new.join(&id);
    fs::create_dir(&live).unwrap();
    assert!(restore(root, &r.removal_id).is_err());
    assert!(live.is_dir() && !record(root, &id).exists());
    fs::rename(&live, new.join("other")).unwrap();
    fs::rename(new.join(format!(".removed-{}", r.removal_id)), &live).unwrap();
    restore(root, &r.removal_id).unwrap();
    assert_eq!(
        fs::read(live.join("saves/Mine/region/r.0.0.mca")).unwrap(),
        b"original"
    );
    assert!(instance(root, &id, true).is_ok());
}

#[cfg(unix)]
#[test]
fn links_inside_backups_or_at_the_staging_root_block_deletion() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    let other = create(root, Loader::Vanilla);
    let unrelated = save(root, &other, "Keep");
    let backups = games(root).unwrap().join(&id).join("backups/old");
    fs::create_dir_all(&backups).unwrap();
    archive(root, &id, true);
    let plan = preview(root, &id, None).unwrap();
    let link = backups.join("linked");
    symlink(&unrelated, &link).unwrap();
    assert!(preview(root, &id, None).is_err());
    assert!(apply(root, &plan, &[]).is_err());
    assert!(link.is_symlink());
    fs::remove_file(link).unwrap();
    let plan = preview(root, &id, None).unwrap();
    let bin = root.join("instances/.removed");
    symlink(&unrelated, &bin).unwrap();
    assert!(apply(root, &plan, &[]).is_err());
    assert!(bin.is_symlink() && backups.is_dir() && record(root, &id).is_file());
    assert_eq!(
        fs::read(unrelated.join("region/r.0.0.mca")).unwrap(),
        b"original"
    );
}

#[cfg(unix)]
#[test]
fn linked_saves_and_destination_do_not_redirect_any_writes() {
    use std::os::unix::fs::symlink;
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let id = create(root, Loader::Vanilla);
    let dest = create(root, Loader::Vanilla);
    let world = save(root, &id, "One");
    archive(root, &id, true);
    let plan = preview(root, &id, Some(&dest)).unwrap();
    let external = root.join("unrelated");
    fs::create_dir(&external).unwrap();
    let target = runtime::game_dir(root, &dest).unwrap();
    symlink(&external, target.join("saves")).unwrap();
    assert!(apply(root, &plan, &[]).is_err());
    assert!(fs::read_dir(&external).unwrap().next().is_none());
    symlink(&world, world.with_file_name("alias")).unwrap();
    assert!(preview(root, &id, None).is_err());
    assert_eq!(
        fs::read(world.join("region/r.0.0.mca")).unwrap(),
        b"original"
    );
}
