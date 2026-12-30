use super::{
    Record, edit_lock, edit_selection, games_directory, metadata, read_library, regular, scan,
    stage, trim, validate_group, write_batch,
};
use crate::migration::GameGuard;
use std::{
    collections::{BTreeSet, HashMap},
    fs, io,
    path::Path,
};

const REGISTRY: &str = ".groups";
pub(super) type Names = BTreeSet<String>;

fn registry(root: &Path) -> io::Result<Names> {
    let path = root.join(REGISTRY);
    let names: Names = match metadata(&path) {
        Ok(meta) if meta.is_file() => serde_json::from_slice(&fs::read(path)?)?,
        Ok(_) => return Err(io::Error::other("Invalid group registry")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(Names::new()),
        Err(e) => return Err(e),
    };
    if names
        .iter()
        .any(|name| name.is_empty() || name.trim() != name || validate_group(name).is_err())
    {
        return Err(io::Error::other("Invalid group registry"));
    }
    Ok(names)
}

pub(super) fn save(root: &Path, names: &Names) -> io::Result<()> {
    stage(root, names)?.persist(root.join(REGISTRY))?;
    Ok(())
}

// A legacy group may exist only on its last member, including an archived one.
fn collect(root: &Path, names: &mut Names, previous: Option<&str>) -> Result<Vec<Record>, String> {
    let mut members = Vec::new();
    scan(root, |mut record| {
        let group = &mut record.instance.group;
        trim(group);
        if Some(group.as_str()) == previous {
            members.push(record);
        } else if !group.is_empty() {
            names.insert(record.instance.group);
        }
    })?;
    Ok(members)
}

pub fn groups(root: &Path) -> Result<Vec<String>, String> {
    read_library(root, || {
        let mut names = registry(root).map_err(|e| e.to_string())?;
        collect(root, &mut names, None)?;
        Ok(names.into_iter().collect())
    })
}

pub(super) fn checkpoint(root: &Path) -> io::Result<()> {
    let mut names = registry(root)?;
    let before = names.len();
    collect(root, &mut names, None).map_err(io::Error::other)?;
    if names.len() != before {
        save(root, &names)?;
    }
    Ok(())
}

pub fn organize(root: &Path, ids: &[String], group: &str) -> Result<(), String> {
    let group = group.trim();
    validate_group(group)?;
    if ids.is_empty() {
        return Ok(());
    }
    edit_selection(
        root,
        ids.iter().map(String::as_str),
        |instances, mut rows| {
            let mut names = registry(instances).map_err(|e| e.to_string())?;
            let before = names.len();
            rows.retain_mut(|record| {
                let current = &mut record.instance.group;
                if current.as_str() == group {
                    return false;
                }
                trim(current);
                if !current.is_empty() && !names.contains(current) {
                    names.insert(std::mem::take(current));
                }
                group.clone_into(current);
                true
            });
            write_batch(instances, &rows, (names.len() != before).then_some(&names))
        },
    )
}

fn group_name(mut value: String) -> Result<String, String> {
    trim(&mut value);
    if value.is_empty() {
        return Err("Group name cannot be empty".into());
    }
    validate_group(&value)?;
    Ok(value)
}

// GameGuard uses the active-instance launch path on Windows. Archived games
// can still have an existing lock and an inherited JVM lease.
enum MemberGuard {
    Game(GameGuard),
    #[cfg(windows)]
    Archived {
        _lock: fs::File,
        game: std::path::PathBuf,
    },
}

impl MemberGuard {
    fn acquire(data: &Path, games: &Path, id: &str, _archived: bool) -> Result<Self, String> {
        #[cfg(windows)]
        if _archived {
            use std::os::windows::fs::OpenOptionsExt;
            use windows_sys::Win32::Storage::FileSystem::{
                FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ, FILE_SHARE_WRITE,
            };
            let game = games.join(id);
            let path = game.join("runtime.lock");
            if game.try_exists().map_err(|e| e.to_string())? {
                super::check_root(&game).map_err(|e| e.to_string())?;
            }
            if path.try_exists().map_err(|e| e.to_string())? {
                metadata(&path).map_err(|e| e.to_string())?;
                if crate::runtime::probe_unregistered(data, id)?.ownership
                    != crate::runtime::SessionOwnership::Ended
                {
                    return Err("A game or installation is already active".into());
                }
                // Deny deletion until commit, so the checked lock cannot be replaced.
                let file = fs::File::options()
                    .read(true)
                    .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
                    .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
                    .open(path)
                    .map_err(|e| e.to_string())?;
                file.try_lock()
                    .map_err(|_| "A game or installation is already active")?;
                return Ok(Self::Archived { _lock: file, game });
            }
        }
        GameGuard::existing(data, games, id).map(Self::Game)
    }

    fn verify(&self) -> io::Result<()> {
        match self {
            Self::Game(guard) => guard.verify(),
            #[cfg(windows)]
            Self::Archived { game, .. } => {
                crate::runtime::projection::ensure_settled(game).map_err(io::Error::other)?;
                crate::mods::ensure_settled(game).map_err(io::Error::other)
            }
        }
    }
}

fn lock_members(root: &Path, previous: &str) -> Result<HashMap<String, MemberGuard>, String> {
    let members = read_library(root, || {
        let mut members = Vec::new();
        scan(root, |record| {
            let row = record.instance;
            if row.group.trim() == previous {
                members.push((row.id, row.archived));
            }
        })?;
        Ok(members)
    })?;
    if members.is_empty() {
        return Ok(HashMap::new());
    }
    let data = root.parent().ok_or("Invalid instance directory")?;
    let games = games_directory(data)?;
    members
        .into_iter()
        .map(|(id, archived)| {
            let guard = MemberGuard::acquire(data, &games, &id, archived)?;
            Ok((id, guard))
        })
        .collect()
}

pub fn edit_group(
    root: &Path,
    previous: Option<String>,
    name: Option<String>,
) -> Result<(), String> {
    let previous = previous.map(group_name).transpose()?;
    let name = name.map(group_name).transpose()?;
    // Like organize, acquire game locks first. Recheck the complete membership
    // under the writer lock so a concurrent move cannot leave a partial rename.
    let guards = if let Some(old) = &previous {
        lock_members(root, old)?
    } else {
        if name.is_none() {
            return Err("Specify a group name".into());
        }
        fs::create_dir_all(root).map_err(|e| e.to_string())?;
        HashMap::new()
    };
    let _lock = edit_lock(root).map_err(|e| e.to_string())?;
    let mut names = registry(root).map_err(|e| e.to_string())?;
    let mut members = collect(root, &mut names, previous.as_deref())?;
    if let Some(old) = &previous
        && !names.remove(old)
        && members.is_empty()
    {
        return Err("Group does not exist".into());
    }
    if let Some(new) = &name
        && (previous == name || names.contains(new))
    {
        return Err("Group already exists".into());
    }
    const CHANGED: &str = "Group membership changed during the edit";
    if members.len() != guards.len() {
        return Err(CHANGED.into());
    }
    for record in &mut members {
        let row = &mut record.instance;
        regular(root, row)?;
        guards
            .get(&row.id)
            .ok_or(CHANGED)?
            .verify()
            .map_err(|e| e.to_string())?;
        name.as_deref()
            .unwrap_or_default()
            .clone_into(&mut row.group);
    }
    if let Some(new) = name {
        names.insert(new);
    }
    write_batch(root, &members, Some(&names))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{Loader, batch_archive, create_with_layout, list, load, update};

    fn member(root: &Path, group: &str) -> String {
        create_with_layout(
            root,
            "Game".into(),
            "26.3".into(),
            Loader::Vanilla,
            2048,
            None,
            Some(group.into()),
        )
        .unwrap()
        .id
    }

    #[test]
    fn empty_groups_are_literal_and_distinct_from_the_default() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().join("instances");
        assert!(groups(root).unwrap().is_empty());
        for invalid in ["", " \t", "a\nb", "a\u{2028}b", &"界".repeat(81)] {
            assert!(edit_group(root, None, Some(invalid.into())).is_err());
        }
        assert!(edit_group(root, None, None).is_err());
        assert!(!root.exists());
        edit_group(root, None, Some("  A/b.*  ".into())).unwrap();
        edit_group(root, None, Some("a/b.*".into())).unwrap();
        let default = member(root, "");
        assert!(edit_group(root, Some("  ".into()), None).is_err());
        assert!(edit_group(root, Some("A/b.*".into()), Some(" ".into())).is_err());
        assert!(edit_group(root, None, Some(" A/b.*".into())).is_err());
        assert!(edit_group(root, Some("missing".into()), None).is_err());
        assert!(edit_group(root, Some("missing".into()), Some("new".into())).is_err());
        assert_eq!(groups(root).unwrap(), ["A/b.*", "a/b.*"]);
        edit_group(root, Some(" A/b.* ".into()), Some(" New ".into())).unwrap();
        edit_group(root, Some("a/b.*".into()), None).unwrap();
        assert_eq!(groups(root).unwrap(), ["New"]);
        assert!(load(root, &default).unwrap().instance.group.is_empty());
        assert!(!tmp.path().join("games").exists());
    }

    #[test]
    fn rename_and_delete_include_archived_members_without_changing_pin_order() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().join("instances");
        let a = member(root, "Old");
        let b = member(root, "Old");
        let c = member(root, "old");
        update(root, &a, "A".into(), 4096, false, true).unwrap();
        update(root, &c, "C".into(), 2048, false, true).unwrap();
        let game = crate::runtime::instance_lock(tmp.path(), &b).unwrap();
        batch_archive(root, std::slice::from_ref(&b), true).unwrap();
        let mut expected = list(root).unwrap();
        assert!(edit_group(root, Some("Old".into()), None).is_err());
        drop(game);
        assert!(edit_group(root, None, Some("Old".into())).is_err());
        assert!(edit_group(root, Some("Old".into()), Some(" old ".into())).is_err());
        assert_eq!(list(root).unwrap(), expected);
        let pin_order = load(root, &a).unwrap().pin_order;
        edit_group(root, Some(" Old ".into()), Some(" New ".into())).unwrap();
        for row in &mut expected {
            if row.id != c {
                row.group = "New".into();
            }
        }
        assert_eq!(list(root).unwrap(), expected);
        assert_eq!(groups(root).unwrap(), ["New", "old"]);
        edit_group(root, Some("New".into()), None).unwrap();
        for row in &mut expected {
            if row.id != c {
                row.group.clear();
            }
        }
        assert_eq!(list(root).unwrap(), expected);
        assert_eq!(load(root, &a).unwrap().pin_order, pin_order);
        assert_eq!(groups(root).unwrap(), ["old"]);
    }

    #[test]
    fn moving_the_last_members_keeps_each_implicit_group_after_reopening() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().join("instances");
        let ids = [member(root, "One"), member(root, "Two")];
        organize(tmp.path(), &ids, "Three").unwrap();
        organize(tmp.path(), &ids, "").unwrap();
        assert!(list(root).unwrap().iter().all(|row| row.group.is_empty()));
        assert_eq!(
            groups(&tmp.path().join("instances")).unwrap(),
            ["One", "Three", "Two"]
        );
        edit_group(root, Some("One".into()), None).unwrap();
        assert_eq!(groups(root).unwrap(), ["Three", "Two"]);
    }

    #[test]
    fn unreadable_registry_never_discards_empty_groups_or_moves_members() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().join("instances");
        let id = member(root, "Old");
        let registry = root.join(REGISTRY);
        let truncated = br#"["Empty","#;
        fs::write(&registry, truncated).unwrap();
        assert!(groups(root).is_err());
        assert!(edit_group(root, None, Some("New".into())).is_err());
        assert!(organize(tmp.path(), std::slice::from_ref(&id), "New").is_err());
        assert_eq!(fs::read(registry).unwrap(), truncated);
        assert_eq!(load(root, &id).unwrap().instance.group, "Old");
    }
    #[test]
    fn failed_registry_commit_rolls_back_even_a_single_member_byte_for_byte() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = member(root, "Old");
        let path = root.join(format!("{id}.json"));
        let original = fs::read(&path).unwrap();
        let mut change = load(root, &id).unwrap();
        change.instance.group = "New".into();
        fs::create_dir(root.join(REGISTRY)).unwrap();
        assert!(write_batch(root, &[change], Some(&Names::from(["New".into()]))).is_err());
        assert_eq!(fs::read(path).unwrap(), original);
        assert!(root.join(REGISTRY).is_dir());
    }
}
