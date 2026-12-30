use serde::{Deserialize, Serialize};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;

mod relocation;

pub use crate::java::{runtime_major, runtime_settings};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct JavaRuntimeSetting {
    pub major: u32,
    pub path: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "StoredPreferences")]
pub struct Preferences {
    pub language: String,
    pub appearance: String,
    pub accent: String,
    pub custom_hue: u16,
    pub motion: String,
    #[serde(default = "default_app_icon")]
    pub app_icon: String,
    #[serde(default = "default_app_icon")]
    pub dark_app_icon: String,
    #[serde(default)]
    pub use_dark_app_icon: bool,
    pub memory_mb: u32,
    pub java_runtimes: Vec<JavaRuntimeSetting>,
    pub games: String,
}

#[derive(Deserialize)]
struct StoredPreferences {
    language: String,
    appearance: String,
    #[serde(default = "default_accent")]
    accent: String,
    #[serde(default = "default_hue")]
    custom_hue: u16,
    #[serde(default = "default_motion")]
    motion: String,
    #[serde(default = "default_app_icon")]
    app_icon: String,
    #[serde(default = "default_app_icon")]
    dark_app_icon: String,
    #[serde(default)]
    use_dark_app_icon: bool,
    memory_mb: u32,
    java_runtimes: Option<Vec<JavaRuntimeSetting>>,
    java21: Option<String>,
    java25: Option<String>,
    games: String,
}

impl From<StoredPreferences> for Preferences {
    fn from(p: StoredPreferences) -> Self {
        Self {
            language: p.language,
            appearance: p.appearance,
            accent: p.accent,
            custom_hue: p.custom_hue,
            motion: p.motion,
            app_icon: p.app_icon,
            dark_app_icon: p.dark_app_icon,
            use_dark_app_icon: p.use_dark_app_icon,
            memory_mb: p.memory_mb,
            games: p.games,
            java_runtimes: p.java_runtimes.unwrap_or_else(|| {
                [(21, p.java21), (25, p.java25)]
                    .into_iter()
                    .filter_map(|(major, path)| path.map(|path| JavaRuntimeSetting { major, path }))
                    .collect()
            }),
        }
    }
}

fn default_accent() -> String {
    "purple".into()
}

fn default_hue() -> u16 {
    261
}

fn default_motion() -> String {
    "full".into()
}

fn default_app_icon() -> String {
    "obsidian".into()
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: "system".into(),
            appearance: "system".into(),
            motion: default_motion(),
            accent: default_accent(),
            custom_hue: default_hue(),
            app_icon: default_app_icon(),
            dark_app_icon: default_app_icon(),
            use_dark_app_icon: false,
            memory_mb: 2048,
            java_runtimes: Vec::new(),
            games: String::new(),
        }
    }
}

impl Preferences {
    fn validate(&self) -> io::Result<()> {
        if !matches!(self.language.as_str(), "system" | "en" | "zh") {
            return Err(io::Error::other("Invalid language"));
        }
        if !matches!(self.motion.as_str(), "full" | "reduced" | "off") {
            return Err(io::Error::other("Invalid motion setting"));
        }
        if !matches!(self.appearance.as_str(), "system" | "light" | "dark") {
            return Err(io::Error::other("Invalid appearance"));
        }
        if self.custom_hue > 360
            || !matches!(
                self.accent.as_str(),
                "purple" | "blue" | "teal" | "green" | "amber" | "coral" | "pink" | "custom"
            )
        {
            return Err(io::Error::other("Invalid theme color"));
        }
        for icon in [&self.app_icon, &self.dark_app_icon] {
            if !matches!(
                icon.as_str(),
                "obsidian"
                    | "calcite"
                    | "andesite"
                    | "diorite"
                    | "blackstone"
                    | "bedrock"
                    | "white_wool"
                    | "black_wool"
            ) {
                return Err(io::Error::other("Invalid application icon"));
            }
        }
        if !(1024..=32768).contains(&self.memory_mb) {
            return Err(io::Error::other("Memory must be 1024–32768 MB"));
        }
        let mut seen = std::collections::BTreeSet::new();
        for entry in &self.java_runtimes {
            if entry.major < 8 || !seen.insert(entry.major) {
                return Err(io::Error::other("Invalid or duplicate Java major"));
            }
        }
        for path in self
            .java_runtimes
            .iter()
            .map(|j| &j.path)
            .chain([&self.games])
        {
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

pub(crate) fn read_file(root: &Path) -> io::Result<Preferences> {
    let path = root.join("preferences.json");
    let value: Preferences = match checked_metadata(&path) {
        Ok(meta) if meta.is_file() => serde_json::from_slice(&fs::read(path)?)?,
        Ok(_) => return Err(io::Error::other("Invalid preferences file")),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Preferences::default(),
        Err(e) => return Err(e),
    };
    value.validate()?;
    Ok(value)
}

// Discovery must not publish a pending relocation or create a game directory.
pub(super) fn games_path_read_only(root: &Path) -> io::Result<PathBuf> {
    let games = read_file(root)?.directory(root);
    if root.starts_with(&games) {
        return Err(io::Error::other("Invalid games directory"));
    }
    Ok(games)
}

fn read(root: &Path) -> io::Result<(Preferences, Option<PathBuf>)> {
    // Resolve any interrupted move before treating a missing default as a new library.
    let value = relocation::recover(root)?;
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

/// Only the fields the user actually edited. Moving a library requires a
/// separate command with the source shown in the confirmation dialog.
#[derive(Default)]
pub struct Patch {
    pub language: Option<String>,
    pub appearance: Option<String>,
    pub accent: Option<String>,
    pub custom_hue: Option<u16>,
    pub motion: Option<String>,
    pub app_icon: Option<String>,
    pub dark_app_icon: Option<String>,
    pub use_dark_app_icon: Option<bool>,
    pub memory_mb: Option<u32>,
    pub java_runtimes: Vec<JavaRuntimeSetting>,
}

impl Patch {
    fn apply(self, value: &mut Preferences) -> Result<(), String> {
        if let Some(v) = self.language {
            value.language = v;
        }
        if let Some(v) = self.appearance {
            value.appearance = v;
        }
        if let Some(v) = self.accent {
            value.accent = v;
        }
        if let Some(v) = self.custom_hue {
            value.custom_hue = v;
        }
        if let Some(v) = self.motion {
            value.motion = v;
        }
        if let Some(v) = self.app_icon {
            value.app_icon = v;
        }
        if let Some(v) = self.dark_app_icon {
            value.dark_app_icon = v;
        }
        if let Some(v) = self.use_dark_app_icon {
            value.use_dark_app_icon = v;
        }
        if let Some(v) = self.memory_mb {
            value.memory_mb = v;
        }
        let mut majors = std::collections::BTreeSet::new();
        for entry in self.java_runtimes {
            if !majors.insert(entry.major) {
                return Err("Duplicate Java major".into());
            }
            if let Some(item) = value
                .java_runtimes
                .iter_mut()
                .find(|v| v.major == entry.major)
            {
                item.path = entry.path;
            } else {
                value.java_runtimes.push(entry);
            }
        }
        Ok(())
    }
}

fn lock_file(root: &Path, name: &str) -> Result<fs::File, String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let path = root.join(name);
    match fs::File::create_new(&path) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => crate::worlds::open_file(&path, true),
        result => result,
    }
    .map_err(|e| e.to_string())
}

/// A preview never creates a lock or completes a pending relocation. If no
/// writer has ever opened storage, callers also verify the source after scanning.
pub(crate) fn existing_storage(root: &Path) -> Result<Option<fs::File>, String> {
    let path = root.join("storage.lock");
    let guard = match checked_metadata(&path) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => None,
        Ok(m) if m.is_file() => {
            let guard = crate::worlds::open_file(&path, false).map_err(|e| e.to_string())?;
            guard
                .try_lock_shared()
                .map_err(|_| "Game storage is in use")?;
            Some(guard)
        }
        _ => return Err("Invalid storage lock".into()),
    };
    relocation::ensure_settled(root)?;
    Ok(guard)
}

pub fn storage(root: &Path, exclusive: bool) -> Result<fs::File, String> {
    let file = lock_file(root, "storage.lock")?;
    if exclusive {
        file.try_lock()
    } else {
        file.try_lock_shared()
    }
    .map_err(|_| "Game storage is in use. Finish active tasks before moving it.".to_string())?;
    #[cfg(windows)]
    if exclusive {
        crate::runtime::check_storage(root)?;
    }
    Ok(file)
}

pub fn patch(root: &Path, patch: Patch) -> Result<Preferences, String> {
    update(root, false, |current| patch.apply(current))
}

pub fn relocate(
    root: &Path,
    expected_source: &str,
    destination: String,
) -> Result<Preferences, String> {
    update(root, true, |current| {
        if current.games != expected_source {
            return Err(
                "The games folder changed. Review its current location before moving it.".into(),
            );
        }
        current.games = destination;
        Ok(())
    })
}

// Existing test fixtures describe whole configurations, not UI mutation intents.
#[cfg(test)]
pub(crate) fn save(root: &Path, value: Preferences) -> Result<(), String> {
    update(root, true, |current| {
        *current = value;
        Ok(())
    })
    .map(drop)
}

fn update(
    root: &Path,
    exclusive: bool,
    change: impl FnOnce(&mut Preferences) -> Result<(), String>,
) -> Result<Preferences, String> {
    let writer = lock_file(root, "settings.lock")?;
    writer.lock().map_err(|e| e.to_string())?;
    let _storage = storage(root, exclusive)?;
    let (previous, source) = read(root).map_err(|e| e.to_string())?;
    let mut value = previous.clone();
    change(&mut value)?;
    store(root, previous, source, &mut value).map_err(|e| e.to_string())?;
    Ok(value)
}

fn store(
    root: &Path,
    previous: Preferences,
    source: Option<PathBuf>,
    value: &mut Preferences,
) -> io::Result<()> {
    value.validate()?;
    let default = root.join("games");
    if Path::new(&value.games) == default {
        value.games.clear();
    }
    let destination = if value.games.is_empty() {
        default.as_path()
    } else {
        Path::new(&value.games)
    };
    let moving = source.as_deref().unwrap_or(&default) != destination;
    // An unavailable JDK must not prevent resetting the other one.
    for entry in &value.java_runtimes {
        if !entry.path.is_empty() && (moving || !previous.java_runtimes.contains(entry)) {
            crate::java::configured(Path::new(&entry.path), entry.major)
                .map_err(io::Error::other)?;
        }
    }
    let staged = stage(root, value)?;
    let commit = || publish(root, staged);
    if !moving {
        return commit();
    }
    relocation::relocate(root, source.as_deref(), previous, value.clone(), commit)
}

fn stage(root: &Path, value: &impl Serialize) -> io::Result<NamedTempFile> {
    let mut staged = NamedTempFile::new_in(root)?;
    serde_json::to_writer(&mut staged, value)?;
    staged.as_file().sync_all()?;
    Ok(staged)
}

fn publish(root: &Path, staged: NamedTempFile) -> io::Result<()> {
    staged
        .persist(root.join("preferences.json"))
        .map(|_| ())
        .map_err(|e| e.error)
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
    fn stale_window_only_updates_its_field_and_cannot_move_a_new_library() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("data");
        let old = root.join("games");
        fs::create_dir_all(&old).unwrap();
        fs::write(old.join("world"), b"unchanged").unwrap();
        let window_a = load(&root).unwrap();
        let window_b = load(&root).unwrap();
        let chosen = temp.path().join("chosen");
        let destination = chosen.to_str().unwrap();
        patch(
            &root,
            Patch {
                language: Some("zh".into()),
                memory_mb: Some(6144),
                ..Default::default()
            },
        )
        .unwrap();
        let moved = relocate(&root, &window_a.games, destination.into()).unwrap();
        assert_eq!(moved.language, "zh");
        let current = patch(
            &root,
            Patch {
                appearance: Some("dark".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(current.games, destination);
        assert_eq!(current.memory_mb, 6144);
        assert_eq!(current.language, "zh");
        assert_eq!(current.appearance, "dark");
        let other = temp.path().join("unconfirmed");
        assert!(relocate(&root, &window_b.games, other.to_str().unwrap().into()).is_err());
        assert_eq!(load(&root).unwrap(), current);
        assert!(!old.exists() && !other.exists());
        assert_eq!(fs::read(chosen.join("world")).unwrap(), b"unchanged");
        let reset = relocate(&root, destination, String::new()).unwrap();
        assert!(reset.games.is_empty());
        assert_eq!(fs::read(old.join("world")).unwrap(), b"unchanged");
    }

    #[test]
    fn patches_merge_java_majors_without_storing_detected_homes() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let mut original = Preferences::default();
        let entry = |major, path: String| JavaRuntimeSetting { major, path };
        original.java_runtimes = vec![
            entry(17, root.join("stale17").display().to_string()),
            entry(21, root.join("stale21").display().to_string()),
        ];
        fs::write(
            root.join("preferences.json"),
            serde_json::to_vec(&original).unwrap(),
        )
        .unwrap();
        let reset = |major| entry(major, String::new());
        let apply = |changes| {
            patch(
                root,
                Patch {
                    java_runtimes: changes,
                    ..Default::default()
                },
            )
        };
        let first = apply(vec![reset(17)]).unwrap();
        assert_eq!(first.java_runtimes[1], original.java_runtimes[1]);
        let both = apply(vec![reset(21)]).unwrap();
        assert_eq!(both.java_runtimes, [reset(17), reset(21)]);
        assert!(apply(vec![reset(31), reset(31)]).is_err());
        assert_eq!(load(root).unwrap(), both);
        assert!(!root.join("games").exists());
    }

    #[test]
    fn normal_settings_do_not_require_an_exclusive_game_lock() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let _reader = storage(root, false).unwrap();
        let current = patch(
            root,
            Patch {
                motion: Some("off".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(current.motion, "off");
        assert!(relocate(root, "", root.join("new").display().to_string()).is_err());
        assert_eq!(load(root).unwrap(), current);
        assert!(!root.join("new").exists());
    }

    #[test]
    fn legacy_theme_and_independent_hue_edits() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::write(
            root.join("preferences.json"),
            br#"{"language":"zh","appearance":"dark","memory_mb":4096,"games":""}"#,
        )
        .unwrap();
        let prefs = load(root).unwrap();
        assert_eq!((prefs.accent.as_str(), prefs.custom_hue), ("purple", 261));
        let color = |name: &str, hue| {
            patch(
                root,
                Patch {
                    accent: Some(name.into()),
                    custom_hue: hue,
                    ..Default::default()
                },
            )
        };
        for hue in [0, 174, 360] {
            color("custom", Some(hue)).unwrap();
            assert_eq!(color("green", None).unwrap().custom_hue, hue);
        }
        let saved = load(root).unwrap();
        assert!(color("custom", Some(361)).is_err());
        assert!(color("unknown", None).is_err());
        assert_eq!(load(root).unwrap(), saved);
    }

    #[test]
    fn legacy_preferences_and_unrelated_changes_preserve_the_selected_icon() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("preferences.json"), br#"{"language":"zh","appearance":"dark","memory_mb":4096,"java21":"","java25":"","games":""}"#).unwrap();
        let mut prefs = load(root).unwrap();
        assert_eq!(prefs.app_icon, "obsidian");
        for icon in [
            "obsidian",
            "calcite",
            "andesite",
            "diorite",
            "blackstone",
            "bedrock",
            "white_wool",
            "black_wool",
        ] {
            prefs.app_icon = icon.into();
            save(root, prefs.clone()).unwrap();
            prefs = load(root).unwrap();
            assert_eq!(prefs.app_icon, icon);
            prefs.memory_mb += 1;
            save(root, prefs.clone()).unwrap();
            assert_eq!(load(root).unwrap(), prefs);
        }
        assert_eq!(prefs.language, "zh");
        assert_eq!(prefs.appearance, "dark");
        for invalid in ["", "../obsidian", "unknown"] {
            assert!(
                save(
                    root,
                    Preferences {
                        app_icon: invalid.into(),
                        ..prefs.clone()
                    }
                )
                .is_err()
            );
            assert_eq!(load(root).unwrap(), prefs);
        }
    }

    #[test]
    fn dark_icon_is_independent_of_the_existing_icon_and_toggle() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("preferences.json"), br#"{"app_icon":"calcite","language":"zh","appearance":"dark","memory_mb":4096,"java21":"","java25":"","games":""}"#).unwrap();
        let mut prefs = load(root).unwrap();
        assert_eq!(prefs.app_icon, "calcite");
        assert_eq!(prefs.dark_app_icon, "obsidian");
        assert!(!prefs.use_dark_app_icon);
        prefs.dark_app_icon = "black_wool".into();
        for enabled in [true, false] {
            prefs.use_dark_app_icon = enabled;
            save(root, prefs.clone()).unwrap();
            assert_eq!(load(root).unwrap(), prefs);
        }
        assert!(
            save(
                root,
                Preferences {
                    dark_app_icon: "unknown".into(),
                    ..prefs.clone()
                }
            )
            .is_err()
        );
        assert_eq!(load(root).unwrap(), prefs);
    }

    #[test]
    fn legacy_motion_defaults_to_full_and_invalid_changes_preserve_other_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        fs::write(root.join("preferences.json"), br#"{"language":"zh","appearance":"dark","memory_mb":4096,"java_runtimes":[{"major":31,"path":""}],"games":""}"#).unwrap();
        let mut prefs = load(root).unwrap();
        assert_eq!(prefs.motion, "full");
        for mode in ["reduced", "full", "off"] {
            prefs.motion = mode.into();
            save(root, prefs.clone()).unwrap();
            assert_eq!(load(root).unwrap(), prefs);
        }
        assert!(
            save(
                root,
                Preferences {
                    motion: "auto".into(),
                    ..prefs.clone()
                }
            )
            .is_err()
        );
        assert_eq!(load(root).unwrap(), prefs);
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
    fn unavailable_jdks_can_be_reset_independently_but_not_reselected_or_moved() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let original = root.join("games");
        let target = root.join("new");
        fs::create_dir(&original).unwrap();
        let stale = Preferences {
            java_runtimes: [21, 25]
                .map(|major| JavaRuntimeSetting {
                    major,
                    path: root
                        .join(format!("removed-{major}"))
                        .to_str()
                        .unwrap()
                        .into(),
                })
                .into(),
            ..Preferences::default()
        };
        for reset_21 in [true, false] {
            fs::write(
                root.join("preferences.json"),
                serde_json::to_vec(&stale).unwrap(),
            )
            .unwrap();
            let mut value = load(&root).unwrap();
            value.language = "zh".into();
            value.games = original.to_str().unwrap().into();
            save(&root, value.clone()).unwrap();
            value.games.clear();
            if reset_21 {
                value.java_runtimes[0].path.clear();
            } else {
                value.java_runtimes[1].path.clear();
            }
            save(&root, value.clone()).unwrap();
            assert!(save(&root, stale.clone()).is_err());
            let moved = Preferences {
                games: target.to_str().unwrap().into(),
                ..value.clone()
            };
            assert!(save(&root, moved).is_err());
            assert_eq!(load(&root).unwrap(), value);
            assert!(original.is_dir());
            assert!(!target.exists());
            save(&root, Preferences::default()).unwrap();
            assert_eq!(load(&root).unwrap(), Preferences::default());
        }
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
        let result = relocation::relocate(&root, Some(&from), custom(&from), custom(&to), publish);
        assert!(result.is_err());
        assert_eq!(fs::read(from.join("save")).unwrap(), b"original");
        assert!(!to.exists());
        let result =
            relocation::relocate(&root, None, Preferences::default(), custom(&to), publish);
        assert!(result.is_err());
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
