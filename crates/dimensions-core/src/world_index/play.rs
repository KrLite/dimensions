use super::{Entry, list, scan};
use crate::{
    library::{self, Instance},
    migration, runtime, world_trust, worlds,
};
use std::{fs, io::ErrorKind, path::Path};

#[derive(Debug)]
pub struct WorldTarget {
    pub world_id: String,
    pub instance_id: String,
    pub folder: String,
    pub requires_copy: bool,
    pub direct: bool,
    pub menu_only: bool,
    /// Opaque, freshness-bound proof required to publish an explicit trial.
    pub trial: Option<String>,
}

fn selected(root: &Path, id: &str) -> Result<(Entry, Vec<Instance>), String> {
    let mut rows = library::list(&root.join("instances"))?;
    rows.retain(|r| !r.archived && matches!(migration::legacy_player(root, r), Ok(false)));
    let world = list(root, &rows)?
        .into_iter()
        .find(|w| w.id == id)
        .ok_or("World no longer available. Refresh the library.")?;
    Ok((world, rows))
}

pub fn resolve(root: &Path, id: &str, instance: Option<&str>) -> Result<WorldTarget, String> {
    let (world, rows) = selected(root, id)?;
    let preferred = instance
        .or(world.default_instance.as_deref())
        .or(world.last_instance.as_deref())
        .unwrap_or(&world.instance_id);
    let row = rows
        .iter()
        .find(|row| row.id == preferred)
        .ok_or("Choose an available instance")?;
    let games = scan::games(root)?;
    let original = games
        .join(&world.instance_id)
        .join("saves")
        .join(&world.folder);
    let environment = world_trust::next_environment(&games.join(&row.id), row)?;
    let permitted =
        row.id == world.instance_id && world_trust::permitted(root, &original, &environment)?;
    let trial = if permitted {
        None
    } else {
        Some(world_trust::trial_token(&original, &environment, &row.id)?)
    };
    Ok(WorldTarget {
        world_id: world.id,
        instance_id: row.id.clone(),
        menu_only: !runtime::supports_quick_play(&row.version) || world.folder.starts_with('-'),
        direct: trial.is_none()
            && runtime::supports_quick_play(&row.version)
            && !world.folder.starts_with('-'),
        requires_copy: trial.is_some(),
        folder: world.folder,
        trial,
    })
}

fn existing_copy(game: &Path, id: &str) -> Result<Option<(String, std::path::PathBuf)>, String> {
    let saves = game.join("saves");
    let entries = match fs::read_dir(&saves) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        result => result.map_err(|error| error.to_string())?,
    };
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let Ok(folder) = entry.file_name().into_string() else {
            continue;
        };
        let path = entry.path();
        if worlds::valid_folder(&folder)
            && scan::world_id(&path).ok().as_deref() == Some(id)
            && worlds::metadata(&path.join("level.dat")).is_ok_and(|metadata| metadata.is_file())
        {
            return Ok(Some((folder, path)));
        }
    }
    Ok(None)
}

fn cleanup_copy(path: &Path, id: &str) -> Result<(), String> {
    let _lease = runtime::world_lease::write(path).map_err(|error| error.to_string())?;
    if scan::world_id(path).map_err(|error| error.to_string())? != id {
        return Err("Published trial changed before cleanup".into());
    }
    fs::remove_dir_all(path).map_err(|error| error.to_string())
}

fn reject_copy(path: &Path, id: &str, error: String) -> Result<WorldTarget, String> {
    cleanup_copy(path, id)
        .map_err(|cleanup| format!("{error}; cannot remove trial copy: {cleanup}"))?;
    Err(error)
}

// Every explicit trial publishes a new physical save, including a trial in the
// owner's instance. The dialog proof binds source state and target environment.
pub fn copy_to(root: &Path, id: &str, instance: &str, trial: &str) -> Result<WorldTarget, String> {
    let (world, rows) = selected(root, id)?;
    let selected = rows
        .iter()
        .find(|row| row.id == instance)
        .ok_or("Choose an available instance")?;

    // A->B and B->A requests take instance locks in one stable order. An
    // owner-target trial takes its single lock only once.
    let mut lock_ids = vec![world.instance_id.as_str(), selected.id.as_str()];
    lock_ids.sort_unstable();
    lock_ids.dedup();
    let _locks = lock_ids
        .into_iter()
        .map(|instance_id| runtime::instance_lock(root, instance_id))
        .collect::<Result<Vec<_>, _>>()?;

    let source = runtime::instance(root, &world.instance_id)?;
    let target = runtime::instance(root, instance)?;
    let games = scan::games(root)?;
    let source_game = games.join(&source.id);
    let target_game = games.join(&target.id);
    let folder = locate(root, &source, id)?;
    let original = source_game.join("saves").join(&folder);
    let environment = world_trust::next_environment(&target_game, &target)?;
    if world_trust::trial_token(&original, &environment, &target.id)? != trial {
        return Err("The world or target environment changed. Choose the trial again.".into());
    }

    // This also proves ledger publication is writable before a copy exists.
    let authority = world_trust::Authority::prepare(root)?;
    if let Some(receipt) = authority.trial(trial).cloned()
        && receipt.instance_id == target.id
        && receipt.world_id != id
        && let Some((copied, path)) = existing_copy(&target_game, &receipt.world_id)?
        && authority.permits(&path, &environment)?
    {
        return Ok(WorldTarget {
            world_id: receipt.world_id,
            instance_id: target.id,
            menu_only: !runtime::supports_quick_play(&target.version) || copied.starts_with('-'),
            direct: runtime::supports_quick_play(&target.version) && !copied.starts_with('-'),
            folder: copied,
            requires_copy: false,
            trial: None,
        });
    }

    let target_game = runtime::game_dir(root, &target.id)?;
    let copied = if source.id == target.id {
        let staging = tempfile::tempdir_in(root).map_err(|error| error.to_string())?;
        let staged = worlds::copy(&source_game, &folder, staging.path(), "copy")?;
        worlds::copy(staging.path(), &staged, &target_game, "copy")?
    } else {
        worlds::copy(&source_game, &folder, &target_game, "copy")?
    };
    let published = target_game.join("saves").join(&copied);
    let new_id = scan::world_id(&published).map_err(|error| error.to_string())?;
    if new_id == id {
        return reject_copy(&published, &new_id, "The copy aliases its source".into());
    }
    let current_environment = match world_trust::next_environment(&target_game, &target) {
        Ok(environment) => environment,
        Err(error) => return reject_copy(&published, &new_id, error),
    };
    if current_environment != environment {
        return reject_copy(
            &published,
            &new_id,
            "The target environment changed while copying".into(),
        );
    }
    match world_trust::trial_token(&original, &environment, &target.id) {
        Ok(current) if current == trial => (),
        Ok(_) => {
            return reject_copy(
                &published,
                &new_id,
                "The original world changed while copying".into(),
            );
        }
        Err(error) => return reject_copy(&published, &new_id, error),
    }
    if let Err(error) =
        authority.admit_trial(&published, &environment, trial.into(), target.id.clone())
    {
        return reject_copy(&published, &new_id, error);
    }
    Ok(WorldTarget {
        world_id: new_id,
        instance_id: target.id,
        menu_only: !runtime::supports_quick_play(&target.version) || copied.starts_with('-'),
        direct: runtime::supports_quick_play(&target.version) && !copied.starts_with('-'),
        folder: copied,
        requires_copy: false,
        trial: None,
    })
}

/// Locate a physical save without granting permission to launch or mutate it.
pub(crate) fn locate(root: &Path, row: &Instance, id: &str) -> Result<String, String> {
    let games = scan::games(root)?;
    let saves = games.join(&row.id).join("saves");
    crate::preferences::checked_metadata(&saves).map_err(|e| e.to_string())?;
    // A launch needs the physical identity only, not a sorted metadata index.
    std::fs::read_dir(&saves)
        .map_err(|e| e.to_string())?
        .filter_map(Result::ok)
        .find_map(|entry| {
            let name = entry.file_name().into_string().ok()?;
            let path = entry.path();
            (worlds::valid_folder(&name)
                && scan::world_id(&path).ok().as_deref() == Some(id)
                && worlds::metadata(&path.join("level.dat")).is_ok_and(|m| m.is_file()))
            .then_some(name)
        })
        .ok_or_else(|| {
            "This world is not in the selected instance. Refresh or make a separate copy.".into()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn create(root: &Path, name: &str, version: &str) -> Instance {
        library::create(
            &root.join("instances"),
            name.into(),
            version.into(),
            library::Loader::Vanilla,
        )
        .unwrap()
    }

    fn setup(root: &Path) -> (Instance, std::path::PathBuf, String) {
        let owner = create(root, "Origin", "26.3");
        let save = runtime::game_dir(root, &owner.id)
            .unwrap()
            .join("saves/Valley");
        fs::create_dir_all(&save).unwrap();
        fs::write(save.join("level.dat"), b"original").unwrap();
        let id = scan::world_id(&save).unwrap();
        (owner, save, id)
    }

    #[test]
    fn safe_current_world_is_direct_but_missing_or_changed_evidence_requires_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (owner, save, id) = setup(root);
        let unknown = resolve(root, &id, Some(&owner.id)).unwrap();
        assert!(unknown.requires_copy && unknown.trial.is_some() && !unknown.direct);
        assert!(super::super::for_launch(root, &owner, &id).is_err());

        let environment =
            world_trust::environment(&runtime::game_dir(root, &owner.id).unwrap(), &owner).unwrap();
        world_trust::admit(root, &save, &environment).unwrap();
        let safe = resolve(root, &id, Some(&owner.id)).unwrap();
        assert!(!safe.requires_copy && safe.trial.is_none() && safe.direct);
        assert_eq!(
            super::super::for_launch(root, &owner, &id).unwrap(),
            "Valley"
        );

        fs::write(save.join("level.dat.new"), b"original").unwrap();
        fs::rename(save.join("level.dat.new"), save.join("level.dat")).unwrap();
        let replaced = resolve(root, &id, Some(&owner.id)).unwrap();
        assert!(replaced.requires_copy && replaced.trial.is_some());
        assert!(super::super::for_launch(root, &owner, &id).is_err());
    }

    #[test]
    fn stale_dialog_is_rejected_and_retry_reuses_one_cross_instance_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (owner, save, id) = setup(root);
        let other = create(root, "Downgrade", "1.19.4");
        let target_game = runtime::game_dir(root, &other.id).unwrap();
        fs::create_dir_all(target_game.join("mods")).unwrap();
        fs::write(target_game.join("mods/package.jar"), b"first").unwrap();

        let selected = resolve(root, &id, Some(&other.id)).unwrap();
        let stale = selected.trial.unwrap();
        fs::write(
            target_game.join("mods/package.jar"),
            b"same name replacement",
        )
        .unwrap();
        assert!(copy_to(root, &id, &other.id, &stale).is_err());
        assert!(!target_game.join("saves").exists());

        let selected = resolve(root, &id, Some(&other.id)).unwrap();
        let trial = selected.trial.unwrap();
        let lock = runtime::world_lease::write(&save).unwrap();
        assert!(copy_to(root, &id, &other.id, &trial).is_err());
        drop(lock);

        let first = copy_to(root, &id, &other.id, &trial).unwrap();
        assert!(!first.requires_copy && first.trial.is_none());
        assert_ne!(first.world_id, id);
        let second = copy_to(root, &id, &other.id, &trial).unwrap();
        assert_eq!(second.world_id, first.world_id);
        assert_eq!(second.folder, first.folder);
        assert_eq!(fs::read(save.join("level.dat")).unwrap(), b"original");
        assert_eq!(
            fs::read(
                target_game
                    .join("saves")
                    .join(&first.folder)
                    .join("level.dat")
            )
            .unwrap(),
            b"original"
        );
        assert_eq!(fs::read_dir(target_game.join("saves")).unwrap().count(), 1);

        let copied = resolve(root, &first.world_id, Some(&other.id)).unwrap();
        assert!(!copied.requires_copy && copied.trial.is_none());
        fs::rename(&save, save.with_file_name("Moved")).unwrap();
        assert_eq!(locate(root, &owner, &id).unwrap(), "Moved");
    }

    #[test]
    fn owner_trial_is_always_a_new_non_overwriting_save_and_is_not_repeated() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (owner, save, id) = setup(root);
        let collision = save.with_file_name("Valley copy");
        fs::create_dir_all(&collision).unwrap();
        fs::write(collision.join("level.dat"), b"keep me").unwrap();

        let selected = resolve(root, &id, Some(&owner.id)).unwrap();
        let trial = selected.trial.unwrap();
        let first = copy_to(root, &id, &owner.id, &trial).unwrap();
        assert_ne!(first.world_id, id);
        assert_ne!(first.folder, "Valley");
        assert_ne!(first.folder, "Valley copy");
        assert_eq!(fs::read(collision.join("level.dat")).unwrap(), b"keep me");
        assert_eq!(fs::read(save.join("level.dat")).unwrap(), b"original");

        let retry = copy_to(root, &id, &owner.id, &trial).unwrap();
        assert_eq!(retry.world_id, first.world_id);
        assert_eq!(retry.folder, first.folder);
        let game = runtime::game_dir(root, &owner.id).unwrap();
        assert_eq!(fs::read_dir(game.join("saves")).unwrap().count(), 3);
        let playable = resolve(root, &first.world_id, Some(&owner.id)).unwrap();
        assert!(!playable.requires_copy && playable.trial.is_none());
    }

    #[test]
    fn replacing_the_original_after_selection_leaves_no_copy() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (owner, save, id) = setup(root);
        let selected = resolve(root, &id, Some(&owner.id)).unwrap();
        let trial = selected.trial.unwrap();
        fs::write(save.join("level.dat.new"), b"replaced").unwrap();
        fs::rename(save.join("level.dat.new"), save.join("level.dat")).unwrap();
        assert!(copy_to(root, &id, &owner.id, &trial).is_err());
        assert_eq!(
            fs::read_dir(runtime::game_dir(root, &owner.id).unwrap().join("saves"))
                .unwrap()
                .count(),
            1
        );
    }

    #[cfg(unix)]
    #[test]
    fn failed_publication_leaves_no_partial_trial() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (_, _, id) = setup(root);
        let target = create(root, "Target", "26.3");
        let target_game = runtime::game_dir(root, &target.id).unwrap();
        let saves = target_game.join("saves");
        fs::create_dir_all(&saves).unwrap();
        let trial = resolve(root, &id, Some(&target.id)).unwrap().trial.unwrap();
        let original = fs::metadata(&saves).unwrap().permissions();
        fs::set_permissions(&saves, fs::Permissions::from_mode(0o555)).unwrap();
        let result = copy_to(root, &id, &target.id, &trial);
        fs::set_permissions(&saves, original).unwrap();
        assert!(result.is_err());
        assert_eq!(fs::read_dir(saves).unwrap().count(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn unwritable_authority_fails_before_an_owner_trial_is_copied() {
        use std::os::unix::fs::PermissionsExt;

        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let (owner, _, id) = setup(root);
        let trial = resolve(root, &id, Some(&owner.id)).unwrap().trial.unwrap();
        let original = fs::metadata(root).unwrap().permissions();
        fs::set_permissions(root, fs::Permissions::from_mode(0o555)).unwrap();
        let result = copy_to(root, &id, &owner.id, &trial);
        fs::set_permissions(root, original).unwrap();
        assert!(result.is_err());
        let game = runtime::game_dir(root, &owner.id).unwrap();
        assert_eq!(fs::read_dir(game.join("saves")).unwrap().count(), 1);
    }
}
