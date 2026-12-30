use super::{Preferences, check_tree, checked_metadata, move_new, publish, read_file, stage};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, BufReader},
    path::Path,
};

const JOURNAL: &str = ".games-relocation.json";

pub(super) fn ensure_settled(root: &Path) -> Result<(), String> {
    match checked_metadata(&root.join(JOURNAL)) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
        Ok(_) => Err("Recover the pending storage move before branching".into()),
    }
}

// An absent source alone is not evidence that we own the destination.
#[derive(Deserialize, Serialize)]
struct Intent {
    before: Preferences,
    after: Preferences,
    directory: (u64, u64),
}

fn identity(path: &Path) -> io::Result<Option<(u64, u64)>> {
    let meta = match checked_metadata(path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        result => result?,
    };
    if !meta.is_dir() {
        return Err(io::Error::other(format!("Not a games directory: {path:?}")));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(Some((meta.dev(), meta.ino())))
    }
    #[cfg(windows)]
    {
        use std::os::windows::{fs::OpenOptionsExt, io::AsRawHandle};
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS,
            FILE_FLAG_OPEN_REPARSE_POINT, GetFileInformationByHandle,
        };
        let file = File::options()
            .read(true)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
            .open(path)?;
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: Both the handle and output buffer live through the synchronous call.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return Err(io::Error::other("Unexpected link in games path"));
        }
        Ok(Some((
            u64::from(info.dwVolumeSerialNumber),
            (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow),
        )))
    }
    #[cfg(not(any(unix, windows)))]
    Err(io::Error::other("Cannot identify the games directory"))
}

impl Intent {
    fn record(&self, path: &Path) -> io::Result<File> {
        let staged = stage(path.parent().unwrap(), self)?;
        staged.as_file().try_lock()?;
        staged.persist_noclobber(path).map_err(|e| e.error)
    }
}

// Readers can share the bridge's storage lock. Only one may finish a pending
// publication, and recovery never moves or removes a game directory.
pub(super) fn recover(root: &Path) -> io::Result<Preferences> {
    let path = root.join(JOURNAL);
    match checked_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => return read_file(root),
        Err(e) => return Err(e),
        Ok(meta) if meta.is_file() => (),
        Ok(_) => return Err(io::Error::other("Invalid games relocation record")),
    }
    let file = File::open(&path)?;
    file.try_lock()?;
    let intent: Intent = serde_json::from_reader(BufReader::new(&file))?;
    intent.before.validate()?;
    intent.after.validate()?;
    let from = intent.before.directory(root);
    let to = intent.after.directory(root);
    let current = read_file(root)?;
    let conflict = || {
        io::Error::other(format!(
            "Cannot safely recover the games move between {from:?} and {to:?}"
        ))
    };
    if root.starts_with(&from)
        || root.starts_with(&to)
        || from.starts_with(&to)
        || to.starts_with(&from)
    {
        return Err(conflict());
    }
    let value = match (identity(&from)?, identity(&to)?) {
        (Some(id), None) if id == intent.directory && current == intent.before => current,
        (None, Some(id)) if id == intent.directory && current == intent.after => current,
        (None, Some(id)) if id == intent.directory && current == intent.before => {
            check_tree(&to)?;
            publish(root, stage(root, &intent.after)?)?;
            intent.after
        }
        _ => return Err(conflict()),
    };
    fs::remove_file(path)?;
    Ok(value)
}

pub(super) fn relocate(
    root: &Path,
    source: Option<&Path>,
    before: Preferences,
    after: Preferences,
    commit: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    let destination = after.directory(root);
    let path = root.join(JOURNAL);
    if destination == path || destination == root.join("preferences.json") {
        return Err(io::Error::other("Invalid games directory"));
    }
    match checked_metadata(&destination) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
        Ok(_) => return Err(io::Error::other("The games folder already exists")),
    }
    let original = if let Some(source) = source {
        if destination.starts_with(source) {
            return Err(io::Error::other(
                "Choose a folder outside the current games directory",
            ));
        }
        for entry in fs::read_dir(source)? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                crate::mod_queue::ensure_settled(&entry.path()).map_err(io::Error::other)?;
                crate::runtime::projection::ensure_settled(&entry.path())
                    .map_err(io::Error::other)?;
            }
        }
        check_tree(source)?;
        source
    } else {
        fs::create_dir(&destination)?;
        &destination
    };
    let directory =
        identity(original)?.ok_or_else(|| io::Error::other("Missing games directory"))?;
    let intent = Intent {
        before,
        after,
        directory,
    };
    let _guard = intent.record(&path)?;
    if let Some(source) = source
        && let Err(e) = move_new(source, &destination)
    {
        fs::remove_file(path)?;
        if e.kind() == io::ErrorKind::CrossesDevices {
            return Err(io::Error::other("Choose a games folder on the same volume"));
        }
        return Err(e);
    }
    let verify_move = || {
        if identity(&destination)? != Some(directory)
            || identity(&intent.before.directory(root))?.is_some()
        {
            return Err(io::Error::other(format!(
                "Games changed during relocation to {destination:?}"
            )));
        }
        Ok(())
    };
    verify_move()?;
    if let Err(error) = commit() {
        verify_move()?;
        let undo = match source {
            Some(source) => move_new(&destination, source),
            // Only the empty directory we just created, never its contents.
            None => fs::remove_dir(&destination),
        };
        if let Err(rollback) = undo {
            return Err(io::Error::other(format!(
                "Cannot publish preferences: {error}. Cannot restore games from {destination:?}: {rollback}"
            )));
        }
        fs::remove_file(path)?;
        return Err(error);
    }
    fs::remove_file(path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        preferences::{load, save},
        runtime::games_root,
    };

    fn setup(root: &Path) -> Intent {
        let source = root.join("games");
        fs::create_dir(&source).unwrap();
        fs::write(source.join("world"), b"original").unwrap();
        Intent {
            before: Preferences::default(),
            after: Preferences {
                games: root.join("moved").to_str().unwrap().into(),
                language: "zh".into(),
                ..Preferences::default()
            },
            directory: identity(&source).unwrap().unwrap(),
        }
    }

    #[test]
    fn patch_recovers_interrupted_move_before_applying_unrelated_fields() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        let intent = setup(&root);
        let from = intent.before.directory(&root);
        let to = intent.after.directory(&root);
        let guard = intent.record(&root.join(JOURNAL)).unwrap();
        move_new(&from, &to).unwrap();
        drop(guard);
        let after = crate::preferences::patch(
            &root,
            crate::preferences::Patch {
                motion: Some("off".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(after.games, intent.after.games);
        assert_eq!(after.language, intent.after.language);
        assert_eq!(after.motion, "off");
        assert_eq!(load(&root).unwrap(), after);
        assert!(!from.exists());
        assert_eq!(fs::read(to.join("world")).unwrap(), b"original");
    }

    #[test]
    fn interrupted_move_finishes_publication_before_runtime_can_recreate_games() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let mut intent = setup(&root);
        for _ in 0..2 {
            let from = intent.before.directory(&root);
            let to = intent.after.directory(&root);
            let guard = intent.record(&root.join(JOURNAL)).unwrap();
            move_new(&from, &to).unwrap();
            assert!(games_root(&root).is_err());
            assert!(!from.exists());
            drop(guard);
            assert_eq!(games_root(&root).unwrap(), to);
            assert_eq!(fs::read(to.join("world")).unwrap(), b"original");
            assert_eq!(read_file(&root).unwrap(), intent.after);
            assert_eq!(load(&root).unwrap(), intent.after);
            assert!(!from.exists());
            assert!(!root.join(JOURNAL).exists());
            std::mem::swap(&mut intent.before, &mut intent.after);
        }
    }

    #[test]
    fn interruptions_before_the_move_and_after_publication_keep_the_published_library() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let intent = setup(&root);
        let path = root.join(JOURNAL);
        drop(intent.record(&path).unwrap());
        assert_eq!(load(&root).unwrap(), intent.before);
        assert!(!path.exists());
        assert!(!intent.after.directory(&root).exists());
        save(&root, intent.after.clone()).unwrap();
        drop(intent.record(&path).unwrap());
        assert_eq!(load(&root).unwrap(), intent.after);
        assert!(!path.exists());
        assert_eq!(fs::read(root.join("moved/world")).unwrap(), b"original");
    }

    #[test]
    fn rollback_collision_blocks_reads_and_writes_until_both_libraries_are_safe() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let intent = setup(&root);
        let from = intent.before.directory(&root);
        let to = intent.after.directory(&root);
        let result = relocate(&root, Some(&from), intent.before, intent.after, || {
            fs::create_dir(&from)?;
            fs::write(from.join("world"), b"other")?;
            Err(io::Error::other("publication failed"))
        });
        assert!(result.is_err());
        assert!(games_root(&root).is_err());
        assert!(save(&root, Preferences::default()).is_err());
        assert_eq!(fs::read(from.join("world")).unwrap(), b"other");
        assert_eq!(fs::read(to.join("world")).unwrap(), b"original");
        assert!(root.join(JOURNAL).is_file());
        move_new(&from, &root.join("other")).unwrap();
        assert_eq!(games_root(&root).unwrap(), to);
        assert_eq!(fs::read(root.join("other/world")).unwrap(), b"other");
    }

    #[test]
    fn failed_initial_publication_never_discards_new_files() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let target = root.join("new");
        let mut after = Preferences {
            games: target.to_str().unwrap().into(),
            ..Preferences::default()
        };
        let result = relocate(&root, None, Preferences::default(), after.clone(), || {
            fs::write(target.join("keep"), b"user")?;
            Err(io::Error::other("publication failed"))
        });
        assert!(result.is_err());
        after.appearance = "dark".into();
        save(&root, after.clone()).unwrap();
        assert_eq!(load(&root).unwrap(), after);
        assert_eq!(fs::read(target.join("keep")).unwrap(), b"user");
        assert!(!root.join("games").exists());
    }

    #[test]
    fn missing_or_substituted_library_and_changed_preferences_fail_closed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let intent = setup(&root);
        let from = intent.before.directory(&root);
        let to = intent.after.directory(&root);
        let offline = root.join("offline");
        drop(intent.record(&root.join(JOURNAL)).unwrap());
        move_new(&from, &offline).unwrap();
        assert!(games_root(&root).is_err());
        assert!(!from.exists());
        fs::create_dir(&to).unwrap();
        fs::write(to.join("keep"), b"unrelated").unwrap();
        assert!(games_root(&root).is_err());
        assert!(!from.exists());
        assert_eq!(fs::read(to.join("keep")).unwrap(), b"unrelated");
        move_new(&to, &root.join("other")).unwrap();
        move_new(&offline, &to).unwrap();
        let mut changed = intent.before;
        changed.language = "en".into();
        publish(&root, stage(&root, &changed).unwrap()).unwrap();
        assert!(games_root(&root).is_err());
        assert_eq!(read_file(&root).unwrap(), changed);
        assert_eq!(fs::read(to.join("world")).unwrap(), b"original");
        assert!(root.join(JOURNAL).is_file());
    }

    #[test]
    fn invalid_records_do_not_enable_default_creation_or_get_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let path = root.join(JOURNAL);
        fs::write(&path, b"{").unwrap();
        assert!(games_root(&root).is_err());
        assert!(save(&root, Preferences::default()).is_err());
        assert!(!root.join("games").exists());
        assert_eq!(fs::read(&path).unwrap(), b"{");
        #[cfg(unix)]
        {
            fs::remove_file(&path).unwrap();
            std::os::unix::fs::symlink(root.join("absent"), &path).unwrap();
            assert!(games_root(&root).is_err());
            assert!(!root.join("games").exists());
            assert!(path.is_symlink());
        }
    }
}
