use super::{Entry, list, scan};
use crate::{
    library::{self, Instance},
    migration, runtime, worlds,
};
use std::path::Path;

#[derive(Debug)]
pub struct WorldTarget {
    pub world_id: String,
    pub instance_id: String,
    pub folder: String,
    pub requires_copy: bool,
    pub direct: bool,
}

fn selected(root: &Path, id: &str) -> Result<(Entry, Vec<Instance>), String> {
    let mut rows = library::list(&root.join("instances"))?;
    rows.retain(|r| !r.archived && matches!(migration::development(root, r), Ok(None)));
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
    Ok(WorldTarget {
        world_id: world.id,
        instance_id: row.id.clone(),
        direct: runtime::supports_quick_play(&row.version) && !world.folder.starts_with('-'),
        requires_copy: row.id != world.instance_id,
        folder: world.folder,
    })
}

// An alternate environment never receives the original save, even for the
// same Minecraft version. Loader names cannot establish mod compatibility.
pub fn copy_to(root: &Path, id: &str, instance: &str) -> Result<WorldTarget, String> {
    let (world, _) = selected(root, id)?;
    if instance == world.instance_id {
        return Err("Choose a different instance for the trial copy".into());
    }
    let _source = runtime::instance_lock(root, &world.instance_id)?;
    let _target = runtime::instance_lock(root, instance)?;
    let source = runtime::instance(root, &world.instance_id)?;
    let target = runtime::instance(root, instance)?;
    if migration::development(root, &source)?.is_some()
        || migration::development(root, &target)?.is_some()
    {
        return Err("Select an active, non-development instance".into());
    }
    let games = scan::games(root)?;
    let from = games.join(&source.id);
    let to = games.join(instance);
    let folder = for_launch(root, &source, id)?;
    let copied = worlds::copy(&from, &folder, &to, "copy")?;
    let new_id = scan::world_id(&to.join("saves").join(&copied)).map_err(|e| e.to_string())?;
    if new_id == id {
        return Err("The copy aliases its source".into());
    }
    Ok(WorldTarget {
        world_id: new_id,
        instance_id: target.id,
        direct: runtime::supports_quick_play(&target.version) && !copied.starts_with('-'),
        folder: copied,
        requires_copy: false,
    })
}

pub(crate) fn for_launch(root: &Path, row: &Instance, id: &str) -> Result<String, String> {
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

    #[test]
    fn changed_targets_launch_a_verified_independent_save_only() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let create = |name: &str, version: &str| {
            library::create(
                &root.join("instances"),
                name.into(),
                version.into(),
                library::Loader::Vanilla,
            )
            .unwrap()
        };
        let owner = create("Origin", "26.3");
        let other = create("Downgrade", "1.19.4");
        let save = runtime::game_dir(root, &owner.id)
            .unwrap()
            .join("saves/Valley");
        fs::create_dir_all(&save).unwrap();
        fs::write(save.join("level.dat"), b"original").unwrap();
        let id = scan::world_id(&save).unwrap();
        let direct = resolve(root, &id, None).unwrap();
        assert!(direct.direct && !direct.requires_copy);
        super::super::configure(root, &id, true, Some(other.id.clone())).unwrap();
        let suggested = resolve(root, &id, None).unwrap();
        assert!(suggested.requires_copy && !suggested.direct);
        assert_eq!(
            resolve(root, &id, Some(&owner.id)).unwrap().instance_id,
            owner.id
        );
        assert!(for_launch(root, &other, &id).is_err());
        let lock = runtime::world_lease::write(&save).unwrap();
        assert!(copy_to(root, &id, &other.id).is_err());
        drop(lock);
        let new = copy_to(root, &id, &other.id).unwrap();
        assert!(!new.direct && !new.requires_copy);
        assert_ne!(new.world_id, id);
        let level = runtime::game_dir(root, &other.id)
            .unwrap()
            .join("saves")
            .join(&new.folder)
            .join("level.dat");
        assert_eq!(fs::read(&level).unwrap(), b"original");
        fs::write(level, b"new").unwrap();
        assert_eq!(fs::read(save.join("level.dat")).unwrap(), b"original");
        assert_eq!(resolve(root, &id, None).unwrap().instance_id, other.id);
        fs::rename(&save, save.with_file_name("Moved")).unwrap();
        assert_eq!(for_launch(root, &owner, &id).unwrap(), "Moved");
    }
}
