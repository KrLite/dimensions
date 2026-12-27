use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preferences {
    pub language: String,
    pub appearance: String,
    pub memory_mb: u32,
    pub java21: String,
    pub java25: String,
    pub games: String,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: "system".into(),
            appearance: "system".into(),
            memory_mb: 2048,
            java21: String::new(),
            java25: String::new(),
            games: String::new(),
        }
    }
}

impl Preferences {
    fn validate(&self) -> io::Result<()> {
        if !matches!(self.language.as_str(), "system" | "en" | "zh") {
            return Err(io::Error::other("Invalid language"));
        }
        if !matches!(self.appearance.as_str(), "system" | "light" | "dark") {
            return Err(io::Error::other("Invalid appearance"));
        }
        if !(1024..=32768).contains(&self.memory_mb) {
            return Err(io::Error::other("Memory must be 1024–32768 MB"));
        }
        for path in [&self.java21, &self.java25, &self.games] {
            if !path.is_empty() {
                absolute(Path::new(path))?;
            }
        }
        Ok(())
    }

    fn directory(&self, root: &Path) -> PathBuf {
        if self.games.is_empty() {
            root.join("games")
        } else {
            PathBuf::from(&self.games)
        }
    }
}

fn absolute(path: &Path) -> io::Result<()> {
    if !path.is_absolute()
        || path.as_os_str().as_encoded_bytes().contains(&0)
        || path.components().any(|c| c == Component::ParentDir)
    {
        return Err(io::Error::other("Choose an absolute path without '..'"));
    }
    Ok(())
}

fn linked(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
    }
    #[cfg(not(windows))]
    meta.is_symlink()
}

// Inspect each component before descending, including when the leaf doesn't exist.
pub(super) fn checked_metadata(path: &Path) -> io::Result<fs::Metadata> {
    absolute(path)?;
    let mut prefix = PathBuf::new();
    let mut parts = path.components().peekable();
    while let Some(part) = parts.next() {
        prefix.push(part);
        // Darwin's system temp paths begin with /var or /tmp, both fixed aliases
        // under /private. Keep rejecting links in user-controlled components.
        #[cfg(target_os = "macos")]
        if prefix == Path::new("/var") || prefix == Path::new("/tmp") {
            prefix = Path::new("/private").join(prefix.file_name().unwrap());
        }
        if matches!(part, Component::Prefix(_)) {
            continue;
        }
        let meta = prefix.symlink_metadata()?;
        if linked(&meta) {
            return Err(io::Error::other(format!("Unexpected link: {prefix:?}")));
        }
        if parts.peek().is_none() {
            return Ok(meta);
        }
        if !meta.is_dir() {
            return Err(io::Error::other(format!("Not a directory: {prefix:?}")));
        }
    }
    Err(io::Error::other("Invalid path"))
}

fn read(root: &Path) -> io::Result<(Preferences, Option<PathBuf>)> {
    let path = root.join("preferences.json");
    let value: Preferences = match checked_metadata(&path) {
        Ok(meta) if meta.is_file() => serde_json::from_slice(&fs::read(path)?)?,
        Ok(_) => return Err(io::Error::other("Invalid preferences file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Preferences::default(),
        Err(e) => return Err(e),
    };
    value.validate()?;
    let games = value.directory(root);
    if root.starts_with(&games) {
        return Err(io::Error::other("Invalid games directory"));
    }
    let source = match checked_metadata(&games) {
        Ok(meta) if meta.is_dir() => Some(games),
        Ok(_) => return Err(io::Error::other("Not a games directory")),
        // Only the initial default may be absent. Never replace a disconnected library.
        Err(e) if e.kind() == io::ErrorKind::NotFound && value.games.is_empty() => None,
        Err(e) => return Err(io::Error::other(format!("Cannot access {games:?}: {e}"))),
    };
    Ok((value, source))
}

pub fn load(root: &Path) -> Result<Preferences, String> {
    read(root)
        .map(|(value, _)| value)
        .map_err(|e| e.to_string())
}

/// The caller holds the runtime lock and excludes running games through publication.
pub fn save(root: &Path, value: Preferences) -> Result<(), String> {
    store(root, value).map_err(|e| e.to_string())
}

fn store(root: &Path, mut value: Preferences) -> io::Result<()> {
    value.validate()?;
    // Don't require a previously selected JDK to still exist in order to replace it.
    for (path, major) in [(&value.java21, 21), (&value.java25, 25)] {
        if !path.is_empty() {
            crate::java::configured(Path::new(path), major).map_err(io::Error::other)?;
        }
    }
    let (previous, source) = read(root)?;
    if Path::new(&value.games) == root.join("games") {
        value.games.clear();
    }
    fs::create_dir_all(root)?;
    let mut staged = NamedTempFile::new_in(root)?;
    serde_json::to_writer(&mut staged, &value)?;
    staged.as_file().sync_all()?;
    let publish = || {
        staged
            .persist(root.join("preferences.json"))
            .map(|_| ())
            .map_err(|e| e.error)
    };
    if Path::new(&previous.games) == Path::new(&value.games) {
        return publish();
    }
    relocate(source.as_deref(), &value.directory(root), publish)
}

fn check_tree(root: &Path) -> io::Result<()> {
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let kind = entry.file_type()?;
            #[cfg(windows)]
            if linked(&entry.metadata()?) {
                return Err(io::Error::other("Link in games directory"));
            }
            if kind.is_dir() {
                dirs.push(entry.path());
            } else if !kind.is_file() {
                return Err(io::Error::other(format!(
                    "Unsafe game entry: {:?}",
                    entry.path()
                )));
            }
        }
    }
    Ok(())
}

fn relocate(
    source: Option<&Path>,
    destination: &Path,
    publish: impl FnOnce() -> io::Result<()>,
) -> io::Result<()> {
    match checked_metadata(destination) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => (),
        Err(e) => return Err(e),
        Ok(_) => return Err(io::Error::other("The games folder already exists")),
    }
    if let Some(source) = source {
        if destination.starts_with(source) {
            return Err(io::Error::other(
                "Choose a folder outside the current games directory",
            ));
        }
        check_tree(source)?;
        if let Err(e) = move_new(source, destination) {
            if e.kind() == io::ErrorKind::CrossesDevices {
                return Err(io::Error::other("Choose a games folder on the same volume"));
            }
            return Err(e);
        }
    } else {
        fs::create_dir(destination)?;
    }
    if let Err(error) = publish() {
        let undo = match source {
            Some(source) => move_new(destination, source),
            None => fs::remove_dir(destination),
        };
        if let Err(rollback) = undo {
            return Err(io::Error::other(format!(
                "Cannot publish preferences: {error}. Cannot restore games from {destination:?}: {rollback}"
            )));
        }
        return Err(error);
    }
    Ok(())
}

// A preflight check followed by std::fs::rename can replace an empty directory
// created in between. Require the filesystem to exclude collisions in both directions.
#[cfg(any(target_os = "macos", target_os = "linux"))]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::{
        ffi::{CString, c_char, c_int, c_uint},
        os::unix::ffi::OsStrExt,
    };
    let from = CString::new(from.as_os_str().as_bytes())?;
    let to = CString::new(to.as_os_str().as_bytes())?;
    #[cfg(target_os = "macos")]
    let result = {
        unsafe extern "C" {
            fn renamex_np(from: *const c_char, to: *const c_char, flags: c_uint) -> c_int;
        }
        const RENAME_EXCL: c_uint = 4;
        // SAFETY: Both NUL-terminated paths live through the call.
        unsafe { renamex_np(from.as_ptr(), to.as_ptr(), RENAME_EXCL) }
    };
    #[cfg(target_os = "linux")]
    let result = {
        unsafe extern "C" {
            fn renameat2(
                from_dir: c_int,
                from: *const c_char,
                to_dir: c_int,
                to: *const c_char,
                flags: c_uint,
            ) -> c_int;
        }
        const AT_FDCWD: c_int = -100;
        const RENAME_NOREPLACE: c_uint = 1;
        // SAFETY: Both NUL-terminated paths live through the call.
        unsafe {
            renameat2(
                AT_FDCWD,
                from.as_ptr(),
                AT_FDCWD,
                to.as_ptr(),
                RENAME_NOREPLACE,
            )
        }
    };
    if result == 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let from = wide(from);
    let to = wide(to);
    // SAFETY: Both paths are NUL-terminated. No replacement or cross-volume copy flags.
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } != 0 {
        Ok(())
    } else {
        Err(io::Error::last_os_error())
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", windows)))]
fn move_new(_: &Path, _: &Path) -> io::Result<()> {
    Err(io::Error::other("Exclusive folder moves are not supported"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn custom(path: &Path) -> Preferences {
        Preferences {
            games: path.to_str().unwrap().into(),
            ..Preferences::default()
        }
    }

    #[test]
    fn defaults_and_validation_preserve_the_last_good_settings() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap().join("data");
        assert_eq!(load(&root).unwrap(), Preferences::default());
        assert!(!root.exists());
        let mut value = Preferences {
            language: "zh".into(),
            appearance: "dark".into(),
            memory_mb: 32768,
            ..Preferences::default()
        };
        save(&root, value.clone()).unwrap();
        assert_eq!(load(&root).unwrap(), value);
        value.language = "en".into();
        value.appearance = "light".into();
        value.memory_mb = 1024;
        save(&root, value.clone()).unwrap();
        for invalid in [
            Preferences {
                language: "fr".into(),
                ..value.clone()
            },
            Preferences {
                appearance: "blue".into(),
                ..value.clone()
            },
            Preferences {
                memory_mb: 1023,
                ..value.clone()
            },
            Preferences {
                memory_mb: 32769,
                ..value.clone()
            },
            custom(Path::new("relative")),
            custom(Path::new(&format!("{}/../escape", root.display()))),
        ] {
            assert!(save(&root, invalid).is_err());
            assert_eq!(load(&root).unwrap(), value);
        }
        fs::write(root.join("preferences.json"), b"{").unwrap();
        assert!(load(&root).is_err());
        assert!(save(&root, value).is_err());
    }

    #[test]
    fn moves_all_games_together_and_can_return_to_automatic() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().canonicalize().unwrap();
        let root = parent.join("data");
        let original = root.join("games");
        let target = parent.join("My games");
        let first = uuid::Uuid::now_v7().to_string();
        let second = uuid::Uuid::now_v7().to_string();
        fs::create_dir_all(original.join(&first).join("saves")).unwrap();
        fs::create_dir(original.join(&second)).unwrap();
        let world = Path::new(&first).join("saves/level.dat");
        fs::write(original.join(&world), b"world").unwrap();
        assert!(save(&root, custom(&original.join("nested"))).is_err());
        let mut value = custom(&target);
        save(&root, value.clone()).unwrap();
        assert!(!original.exists());
        assert_eq!(fs::read(target.join(&world)).unwrap(), b"world");
        assert!(target.join(&second).is_dir());
        value.appearance = "dark".into();
        save(&root, value.clone()).unwrap();
        assert_eq!(load(&root).unwrap(), value);
        fs::create_dir(&original).unwrap();
        assert!(save(&root, Preferences::default()).is_err());
        assert_eq!(load(&root).unwrap(), value);
        fs::remove_dir(&original).unwrap();
        save(&root, Preferences::default()).unwrap();
        assert!(!target.exists());
        assert_eq!(fs::read(original.join(world)).unwrap(), b"world");
        assert!(original.join(second).is_dir());
    }

    #[test]
    fn never_adopts_existing_folders_or_replaces_an_unavailable_library() {
        let dir = tempfile::tempdir().unwrap();
        let parent = dir.path().canonicalize().unwrap();
        let root = parent.join("data");
        let user = parent.join("user");
        fs::create_dir(&user).unwrap();
        assert!(save(&root, custom(&user)).is_err());
        fs::write(user.join("keep"), b"keep").unwrap();
        assert!(save(&root, custom(&user)).is_err());
        let games = parent.join("new");
        save(&root, custom(&games)).unwrap();
        assert!(games.is_dir());
        assert_eq!(fs::read(user.join("keep")).unwrap(), b"keep");
        fs::remove_dir(&games).unwrap();
        assert!(save(&root, Preferences::default()).is_err());
        assert!(!root.join("games").exists());
    }

    #[test]
    fn failed_publication_restores_the_original_and_never_clobbers_a_collision() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let from = root.join("source");
        let to = root.join("new");
        fs::create_dir(&from).unwrap();
        fs::write(from.join("save"), b"original").unwrap();
        let blocked = root.join("preferences.json");
        fs::create_dir(&blocked).unwrap();
        let publish = || {
            NamedTempFile::new_in(&root)?
                .persist(&blocked)
                .map(|_| ())
                .map_err(|e| e.error)
        };
        assert!(relocate(Some(&from), &to, publish).is_err());
        assert_eq!(fs::read(from.join("save")).unwrap(), b"original");
        assert!(!to.exists());
        assert!(relocate(None, &to, publish).is_err());
        assert!(!to.exists());
        fs::create_dir(&to).unwrap();
        assert!(move_new(&from, &to).is_err());
        assert!(to.is_dir());
        assert_eq!(fs::read(from.join("save")).unwrap(), b"original");
    }

    #[cfg(unix)]
    #[test]
    fn refuses_links_in_settings_games_and_destination_ancestors() {
        use std::os::unix::fs::symlink;
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let outside = root.join("outside");
        let alias = root.join("alias");
        let games = root.join("games");
        fs::create_dir(&outside).unwrap();
        symlink(&outside, &alias).unwrap();
        assert!(save(&root, custom(&alias.join("new"))).is_err());
        assert!(!outside.join("new").exists());
        symlink(&outside, &games).unwrap();
        assert!(save(&root, custom(&root.join("new"))).is_err());
        fs::remove_file(&games).unwrap();
        fs::create_dir_all(games.join("instance")).unwrap();
        symlink(&outside, games.join("instance/saves")).unwrap();
        assert!(save(&root, custom(&root.join("new"))).is_err());
        assert!(!root.join("new").exists());
        symlink(outside.join("missing"), root.join("preferences.json")).unwrap();
        assert!(load(&root).is_err());
        assert!(save(&root, Preferences::default()).is_err());
    }
}
