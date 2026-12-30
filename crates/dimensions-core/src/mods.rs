mod preflight;

use crate::{
    library::{Instance, Loader},
    neo_mod, requirements,
};
use serde::{
    Deserialize, Serialize,
    de::{DeserializeOwned, IgnoredAny},
};
use std::{
    fs::{self, File},
    io::{self, BufReader, ErrorKind, Read, Seek},
    path::{Path, PathBuf},
};
use tempfile::NamedTempFile;
use zip::ZipArchive;

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Target {
    Fabric,
    NeoForge(NeoForge),
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NeoForge {
    pub(crate) minecraft: String,
    pub(crate) version: String,
}

impl Target {
    pub fn for_instance(row: &Instance) -> Result<Self, String> {
        if let Loader::NeoForge(version) = &row.loader
            && crate::neo::supported(row)?
        {
            return Ok(Self::NeoForge(NeoForge {
                minecraft: row.version.clone(),
                version: version.clone(),
            }));
        }
        if row.loader.supported_fabric()? {
            return Ok(Self::Fabric);
        }
        Err("This instance uses Vanilla".into())
    }
}

fn neo_display(file: &File, target: &NeoForge) -> io::Result<(String, String)> {
    let entries = neo_mod::inspect(file, target)?;
    let version = entries
        .first()
        .ok_or_else(|| io::Error::other("Empty NeoForge JAR"))?
        .version
        .clone();
    let name = entries
        .iter()
        .map(|m| m.name.as_str())
        .collect::<Vec<_>>()
        .join(", ");
    Ok((name, version))
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Mod {
    pub filename: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub issues: Vec<ModIssue>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct ModIssue {
    pub id: String,
    pub constraint: String,
    pub installed: Option<String>,
    pub disabled: Option<String>,
}

// Import, toggling and log repair only need the identity, not dependency metadata.
#[derive(Deserialize)]
struct Fabric<T = IgnoredAny> {
    #[serde(default, rename = "schemaVersion")]
    schema_version: u32,
    id: String,
    name: Option<String>,
    version: String,
    #[serde(default)]
    environment: T,
    #[serde(default)]
    side: T,
    #[serde(default)]
    depends: T,
    #[serde(default)]
    provides: T,
    #[serde(default)]
    jars: T,
}

fn metadata(path: &Path) -> io::Result<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    let linked = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    if linked {
        return Err(io::Error::other(format!(
            "Unexpected link: {}",
            path.display()
        )));
    }
    Ok(meta)
}

fn directory(game: &Path, create: bool) -> io::Result<PathBuf> {
    let mods = game.join("mods");
    for path in [game, mods.as_path()] {
        if create {
            fs::create_dir_all(path)?;
        }
        if !metadata(path)?.is_dir() {
            return Err(io::Error::other(format!(
                "Not a directory: {}",
                path.display()
            )));
        }
    }
    Ok(mods)
}

fn regular(path: &Path) -> io::Result<()> {
    if !metadata(path)?.is_file() {
        return Err(io::Error::other(format!("Not a file: {}", path.display())));
    }
    Ok(())
}

// Serialize the ID check and publication, even for imports with different filenames.
fn lock(game: &Path) -> io::Result<File> {
    let path = game.join(".mods.lock");
    let file = match File::create_new(&path) {
        Err(e) if e.kind() == ErrorKind::AlreadyExists => {
            regular(&path)?;
            File::options().read(true).write(true).open(path)?
        }
        result => result?,
    };
    file.lock()?;
    Ok(file)
}

fn jar_name(filename: &str) -> io::Result<&str> {
    let jar = filename.strip_suffix(".disabled").unwrap_or(filename);
    if !jar.ends_with(".jar")
        || jar.starts_with('.')
        || jar.contains(['/', '\\', ':'])
        || jar.chars().any(char::is_control)
        || jar.len() + ".disabled".len() > 255
    {
        return Err(io::Error::other("Invalid mod filename"));
    }
    Ok(jar)
}

fn read_entry<R: Read + Seek>(
    archive: &mut ZipArchive<R>,
    name: &str,
    limit: u64,
) -> io::Result<Vec<u8>> {
    let entry = archive
        .by_name(name)
        .map_err(|e| io::Error::other(format!("Cannot read {name}: {e}")))?;
    let size = entry.size();
    if !entry.is_file() || size > limit {
        return Err(io::Error::other(format!("Invalid {name} entry")));
    }
    let mut bytes = Vec::with_capacity(size as usize);
    entry.take(size + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 != size {
        return Err(io::Error::other(format!("Incorrect {name} size")));
    }
    Ok(bytes)
}

fn read_fabric<R: Read + Seek, T: Default + DeserializeOwned>(
    archive: &mut ZipArchive<R>,
) -> io::Result<Fabric<T>> {
    if archive.file_names().any(|name| {
        name.contains(['\\', '\0'])
            || name
                .split('/')
                .next()
                .is_some_and(|part| part.contains(':'))
            || name
                .strip_suffix('/')
                .unwrap_or(name)
                .split('/')
                .any(|part| matches!(part, "" | "." | ".."))
    }) {
        return Err(io::Error::other("Unsafe JAR entry"));
    }
    let bytes = read_entry(archive, "fabric.mod.json", 1024 * 1024)?;
    let fabric: Fabric<T> = serde_json::from_slice(&bytes)?;
    if fabric.schema_version > 1
        || !requirements::valid_id(&fabric.id)
        || fabric.version.is_empty()
        || fabric.version.len() > 256
        || fabric
            .version
            .contains(|c: char| c.is_whitespace() || c.is_control())
    {
        return Err(io::Error::other("Invalid Fabric mod schema, ID or version"));
    }
    Ok(fabric)
}

fn inspect(file: &File) -> io::Result<Fabric> {
    read_fabric(&mut ZipArchive::new(BufReader::new(file))?)
}

fn installed(path: &Path) -> io::Result<Fabric> {
    regular(path)?;
    inspect(&File::open(path)?).map_err(|e| io::Error::other(format!("{}: {e}", path.display())))
}

fn visit(dir: &Path, mut f: impl FnMut(String, &Path) -> io::Result<()>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let Ok(filename) = entry.file_name().into_string() else {
            continue;
        };
        if filename.starts_with('.')
            || !(filename.ends_with(".jar") || filename.ends_with(".jar.disabled"))
        {
            continue;
        }
        jar_name(&filename)?;
        f(filename, &entry.path())?;
    }
    Ok(())
}

// A launcher.log outlives a repair. Match the actual Fabric ID, never the
// filename or display name, before offering another download.
pub fn enabled_versions(
    game: &Path,
    issues: &[crate::requirements::Requirement],
) -> io::Result<std::collections::HashMap<String, String>> {
    let mut versions = std::collections::HashMap::new();
    if !issues.iter().any(crate::requirements::can_install) {
        return Ok(versions);
    }
    let dir = match directory(game, false) {
        Ok(dir) => dir,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(versions),
        Err(e) => return Err(e),
    };
    visit(&dir, |name, path| {
        if name.ends_with(".jar") {
            regular(path)?;
            if let Ok(item) = inspect(&File::open(path)?)
                && issues.iter().any(|r| r.id == item.id)
                && versions.insert(item.id, item.version).is_some()
            {
                return Err(io::Error::other("Duplicate enabled Fabric ID"));
            }
        }
        Ok(())
    })?;
    Ok(versions)
}

pub fn list(
    game: &Path,
    target: Target,
    minecraft: &str,
    loader_version: &str,
) -> Result<Vec<Mod>, String> {
    let dir = match directory(game, false) {
        Ok(dir) => dir,
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
        Err(e) => return Err(e.to_string()),
    };
    let mut mods = Vec::new();
    let mut preflight = preflight::Preflight::default();
    visit(&dir, |filename, path| {
        regular(path)?;
        let file = File::open(path)?;
        let enabled = filename.ends_with(".jar");
        let (name, version) = match &target {
            Target::Fabric => preflight.inspect(&file, mods.len(), enabled),
            Target::NeoForge(neo) => neo_display(&file, neo).unwrap_or_default(),
        };
        mods.push(Mod {
            enabled,
            filename,
            name,
            version,
            issues: Vec::new(),
        });
        Ok(())
    })
    .map_err(|e| e.to_string())?;
    if target == Target::Fabric {
        preflight.check(&mut mods, minecraft, loader_version);
    }
    mods.sort_unstable_by(|a, b| {
        a.name
            .cmp(&b.name)
            .then_with(|| a.filename.cmp(&b.filename))
    });
    Ok(mods)
}

fn check_duplicate(dir: &Path, jar: &str, id: &str, enabling: bool) -> io::Result<()> {
    visit(dir, |filename, path| {
        if enabling && filename.ends_with(".disabled") {
            return Ok(());
        }
        let base = filename.strip_suffix(".disabled").unwrap_or(&filename);
        let duplicate = if filename.ends_with(".disabled") {
            regular(path)?;
            inspect(&File::open(path)?).is_ok_and(|item| item.id == id)
        } else {
            installed(path)?.id == id
        };
        if base.eq_ignore_ascii_case(jar) || duplicate {
            return Err(io::Error::other(format!(
                "Mod already installed: {filename}"
            )));
        }
        Ok(())
    })
}

// Caller holds .mods.lock. Disabled files reserve IDs but cannot satisfy dependencies.
pub(crate) fn validate_neo(
    dir: &Path,
    mut enabled: Vec<neo_mod::Entry>,
    skip: Option<&Path>,
    target: &NeoForge,
) -> io::Result<()> {
    let incoming = enabled.len();
    visit(dir, |filename, path| {
        if Some(path) == skip {
            return Ok(());
        }
        regular(path)?;
        let result = neo_mod::inspect(&File::open(path)?, target);
        if filename.ends_with(".disabled") {
            if let Ok(entries) = result
                && entries
                    .iter()
                    .any(|e| enabled[..incoming].iter().any(|item| item.id == e.id))
            {
                return Err(io::Error::other(format!(
                    "Mod already installed: {filename}"
                )));
            }
        } else {
            enabled.extend(result.map_err(|e| io::Error::other(format!("{filename}: {e}")))?);
        }
        Ok(())
    })?;
    neo_mod::validate(&enabled, target)
}

pub(crate) fn ensure_settled(game: &Path) -> Result<(), String> {
    crate::swap::ensure_settled(game)
}

pub(crate) fn recover(game: &Path) -> Result<(), String> {
    let lock_path = game.join(".mods.lock");
    if crate::swap::ensure_settled(game).is_ok()
        && matches!(lock_path.symlink_metadata(), Err(error) if error.kind() == ErrorKind::NotFound)
    {
        return Ok(());
    }
    let _lock = lock(game).map_err(|error| error.to_string())?;
    crate::swap::recover_locked(game)
}

pub fn import(game: &Path, source: &Path, target: Target) -> Result<(), String> {
    install(game, source, target).map_err(|e| e.to_string())
}

fn install(game: &Path, source: &Path, target: Target) -> io::Result<()> {
    let filename = source
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| s.ends_with(".jar"))
        .ok_or_else(|| io::Error::other("Select a .jar file"))?;
    jar_name(filename)?;
    regular(source)?;
    let mut input = File::open(source)?;
    let dir = directory(game, true)?;
    let mut staged = NamedTempFile::new_in(&dir)?;
    io::copy(&mut input, staged.as_file_mut())?;
    // Validate exactly the bytes being published, not a second read of the source.
    staged.as_file().sync_all()?;
    let _lock = lock(game)?;
    crate::swap::recover_locked(game).map_err(io::Error::other)?;
    match target {
        Target::Fabric => check_duplicate(&dir, filename, &inspect(staged.as_file())?.id, false)?,
        Target::NeoForge(neo) => {
            if dir.join(format!("{filename}.disabled")).try_exists()? {
                return Err(io::Error::other("Mod filename already installed"));
            }
            let entries = neo_mod::inspect(staged.as_file(), &neo)?;
            validate_neo(&dir, entries, None, &neo)?;
        }
    }
    crate::swap::publish(game, vec![(staged, dir.join(filename))]).map_err(io::Error::other)
}

pub fn toggle(game: &Path, filename: &str, loader: Target) -> Result<(), String> {
    switch(game, filename, loader, None).map_err(|e| e.to_string())
}

pub fn enable_dependency(
    game: &Path,
    minecraft: &str,
    dependency: &str,
    filename: &str,
    loader_version: &str,
) -> Result<(), String> {
    switch(
        game,
        filename,
        Target::Fabric,
        Some((minecraft, dependency, loader_version)),
    )
    .map_err(|e| e.to_string())
}

fn switch(
    game: &Path,
    filename: &str,
    loader: Target,
    repair: Option<(&str, &str, &str)>,
) -> io::Result<()> {
    let jar = jar_name(filename)?;
    let dir = directory(game, false)?;
    let _lock = lock(game)?;
    crate::swap::recover_locked(game).map_err(io::Error::other)?;
    if let Some((minecraft, dependency, loader_version)) = repair {
        let current =
            list(game, Target::Fabric, minecraft, loader_version).map_err(io::Error::other)?;
        if !current
            .iter()
            .flat_map(|m| &m.issues)
            .any(|issue| issue.id == dependency && issue.disabled.as_deref() == Some(filename))
        {
            return Err(io::Error::other(
                "Mods changed. Check the dependency again.",
            ));
        }
    }
    let source = dir.join(filename);
    regular(&source)?;
    let target = if jar == filename {
        if let Target::NeoForge(neo) = &loader
            && neo_mod::inspect(&File::open(&source)?, neo).is_ok()
        {
            validate_neo(&dir, Vec::new(), Some(&source), neo)?;
        }
        dir.join(format!("{jar}.disabled"))
    } else {
        match loader {
            Target::Fabric => check_duplicate(&dir, jar, &installed(&source)?.id, true)?,
            Target::NeoForge(neo) => {
                let entries = neo_mod::inspect(&File::open(&source)?, &neo)?;
                validate_neo(&dir, entries, Some(&source), &neo)?;
            }
        }
        dir.join(jar)
    };
    match target.symlink_metadata() {
        Err(error) if error.kind() == ErrorKind::NotFound => {
            crate::swap::rename(game, &source, &target).map_err(io::Error::other)
        }
        Err(error) => Err(error),
        Ok(_) => Err(io::Error::other("Mod destination already exists")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    const LEAF: &str = r#"{"schemaVersion":1,"id":"leaf","name":"Leaf","version":"1.2"}"#;

    fn jar(path: &Path, entries: &[(&str, &str)]) {
        let mut writer = ZipWriter::new(File::create(path).unwrap());
        for &(name, data) in entries {
            writer
                .start_file(name, SimpleFileOptions::default())
                .unwrap();
            writer.write_all(data.as_bytes()).unwrap();
        }
        writer.finish().unwrap();
    }

    fn instance() -> Instance {
        serde_json::from_str(
            r#"{"id":"test","name":"Test","version":"26.4.1",
                "loader":{"type":"NeoForge","version":"26.4.1.7-beta"}}"#,
        )
        .unwrap()
    }

    fn neo() -> Target {
        Target::for_instance(&instance()).unwrap()
    }

    #[test]
    fn neo_rejects_mismatched_loader_and_forge() {
        let mut row = instance();
        row.loader = Loader::NeoForge("26.3.0.119".into());
        assert!(Target::for_instance(&row).is_err());
        row.loader = Loader::Forge("26.4.1-68.0.9".into());
        assert!(Target::for_instance(&row).is_err());
    }

    #[test]
    fn neo_uses_instance_versions_for_import_listing_and_toggling() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("instance");
        let source = root.path().join("tree.jar");
        let descriptor = r#"
            [[mods]]
            modId = "tree"
            version = "1.2"
            [[dependencies.tree]]
            modId = "minecraft"
            versionRange = "[26.4.1]"
            [[dependencies.tree]]
            modId = "neoforge"
            type = "incompatible"
            versionRange = "[26.4.1.8-beta,)"
        "#;
        jar(&source, &[("META-INF/neoforge.mods.toml", descriptor)]);
        let mut row = instance();
        row.loader = Loader::NeoForge("26.4.1.8-beta".into());
        let newer = || Target::for_instance(&row).unwrap();
        let error = import(&game, &source, newer()).unwrap_err();
        assert!(error.contains("conflicts with neoforge") && error.contains("found 26.4.1.8-beta"));
        assert!(!game.join("mods/tree.jar").exists());
        import(&game, &source, neo()).unwrap();
        let listed = list(&game, neo(), "26.4.1", "26.4.1.7-beta").unwrap();
        assert_eq!(listed[0].name, "tree");
        assert_eq!(listed[0].version, "1.2");
        toggle(&game, "tree.jar", neo()).unwrap();
        assert!(toggle(&game, "tree.jar.disabled", newer()).is_err());
        assert!(game.join("mods/tree.jar.disabled").exists());
        toggle(&game, "tree.jar.disabled", neo()).unwrap();
        assert!(game.join("mods/tree.jar").exists());
    }

    #[test]
    fn neo_checks_dependents_and_disabled_files_before_renaming() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("instance");
        let dep = root.path().join("lib.jar");
        let leaf = root.path().join("leaf.jar");
        let meta = "META-INF/neoforge.mods.toml";
        jar(
            &dep,
            &[(
                meta,
                "[[mods]]\nmodId='base_lib'\nversion='1.9'\n\
                 [[dependencies.base_lib]]\nmodId='neoforge'\nversionRange='[26.4.1.7-beta]'",
            )],
        );
        jar(
            &leaf,
            &[(
                meta,
                "[[mods]]\nmodId='leaf'\nversion='2'\n[[dependencies.leaf]]\nmodId='base_lib'\ntype='required'\nversionRange='[1,2)'",
            )],
        );
        assert!(
            import(&game, &leaf, neo())
                .unwrap_err()
                .contains("base_lib")
        );
        assert!(!game.join("mods/leaf.jar").exists());
        import(&game, &dep, neo()).unwrap();
        import(&game, &leaf, neo()).unwrap();
        assert!(toggle(&game, "lib.jar", neo()).is_err());
        assert!(
            list(&game, neo(), "26.4.1", "26.4.1.7-beta")
                .unwrap()
                .iter()
                .all(|m| m.enabled && m.issues.is_empty())
        );
        toggle(&game, "leaf.jar", neo()).unwrap();
        toggle(&game, "lib.jar", neo()).unwrap();
        assert!(toggle(&game, "leaf.jar.disabled", neo()).is_err());
        assert!(game.join("mods/leaf.jar.disabled").exists());
        toggle(&game, "lib.jar.disabled", neo()).unwrap();
        toggle(&game, "leaf.jar.disabled", neo()).unwrap();
        let bad = game.join("mods/bad.jar");
        jar(&bad, &[("fabric.mod.json", LEAF)]);
        toggle(&game, "bad.jar", neo()).unwrap();
        assert!(toggle(&game, "bad.jar.disabled", neo()).is_err());
    }

    #[test]
    fn clean_recovery_and_settled_probe_create_no_artifacts() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing");
        ensure_settled(&missing).unwrap();
        recover(&missing).unwrap();
        assert!(!missing.exists());

        let game = root.path().join("game");
        fs::create_dir(&game).unwrap();
        ensure_settled(&game).unwrap();
        recover(&game).unwrap();
        assert!(fs::read_dir(&game).unwrap().next().is_none());
    }

    #[test]
    fn imports_and_switches_only_the_selected_jar() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("games/instance");
        assert!(
            list(&game, Target::Fabric, "1.21.11", "0.16.14")
                .unwrap()
                .is_empty()
        );
        assert!(!game.exists());
        let source = root.path().join("one.jar");
        jar(&source, &[("fabric.mod.json", LEAF)]);
        import(&game, &source, Target::Fabric).unwrap();
        let other = root.path().join("two.jar");
        jar(
            &other,
            &[("fabric.mod.json", r#"{"id":"wood","version":"2"}"#)],
        );
        import(&game, &other, Target::Fabric).unwrap();
        let dir = game.join("mods");
        fs::write(dir.join("notes.txt"), "ignore").unwrap();
        toggle(&game, "one.jar", Target::Fabric).unwrap();
        assert_eq!(
            list(&game, Target::Fabric, "1.21.11", "0.16.14").unwrap(),
            [
                Mod {
                    filename: "one.jar.disabled".into(),
                    name: "Leaf".into(),
                    version: "1.2".into(),
                    enabled: false,
                    issues: Vec::new(),
                },
                Mod {
                    filename: "two.jar".into(),
                    name: "wood".into(),
                    version: "2".into(),
                    enabled: true,
                    issues: Vec::new(),
                },
            ]
        );
        assert!(!dir.join("one.jar").exists());
        toggle(&game, "one.jar.disabled", Target::Fabric).unwrap();
        assert!(
            list(&game, Target::Fabric, "1.21.11", "0.16.14")
                .unwrap()
                .iter()
                .all(|m| m.enabled)
        );
        assert_eq!(
            fs::read(dir.join("one.jar")).unwrap(),
            fs::read(source).unwrap()
        );
        assert_eq!(
            fs::read(dir.join("two.jar")).unwrap(),
            fs::read(other).unwrap()
        );
    }

    #[test]
    fn preflight_checks_only_enabled_client_dependencies_against_the_instance() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path();
        let dir = directory(game, true).unwrap();
        let meta = "fabric.mod.json";
        jar(
            &dir.join("client.jar"),
            &[(
                meta,
                r#"{
            "schemaVersion":1,"id":"client","version":"1","environment":"client",
            "depends":{"minecraft":["26.3","26.4.x"],"java":">=25","fabricloader":">=0.17","fabric-loader":">=0.17",
                       "other":"~2.1","opaque":">2","unknown":"bad range","invalid/id":"*"},
            "recommends":{"optional":"*"},"suggests":{"another":"*"},"breaks":{"other":"*"}
        }"#,
            )],
        );
        jar(
            &dir.join("other.jar"),
            &[(meta, r#"{"id":"other","version":"2.2"}"#)],
        );
        jar(
            &dir.join("opaque.jar"),
            &[(meta, r#"{"id":"opaque","version":"snapshot"}"#)],
        );
        jar(
            &dir.join("server.jar"),
            &[(
                meta,
                r#"{"id":"server","version":"1","environment":"server","depends":{"absent":"*"}}"#,
            )],
        );
        jar(
            &dir.join("off.jar.disabled"),
            &[(
                meta,
                r#"{"id":"off","version":"1","depends":{"absent":"*"}}"#,
            )],
        );
        let rows = list(game, Target::Fabric, "1.21.11", "0.16.14").unwrap();
        assert_eq!(rows[0].filename, "client.jar");
        assert!(rows[1..].iter().all(|m| m.issues.is_empty()));
        let found: Vec<_> = rows[0]
            .issues
            .iter()
            .map(|issue| {
                (
                    issue.id.as_str(),
                    issue.constraint.as_str(),
                    issue.installed.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            found,
            [
                ("fabric-loader", ">=0.17", Some("0.16.14")),
                ("fabricloader", ">=0.17", Some("0.16.14")),
                ("java", ">=25", Some("21")),
                ("minecraft", "26.3 || 26.4.x", Some("1.21.11")),
                ("other", "~2.1", Some("2.2")),
            ]
        );
        let rows = list(game, Target::Fabric, "26.4.1", "0.17.0").unwrap();
        assert_eq!(
            rows[0]
                .issues
                .iter()
                .map(|i| i.id.as_str())
                .collect::<Vec<_>>(),
            ["other"]
        );
    }

    #[test]
    fn preflight_offers_only_a_unique_compatible_file_and_tracks_toggles() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path();
        let dir = directory(game, true).unwrap();
        let meta = "fabric.mod.json";
        jar(
            &dir.join("seed.jar"),
            &[(
                meta,
                r#"{"id":"seed","version":"1","depends":{"leaf":[">=1.1 <2","3.x"]}}"#,
            )],
        );
        jar(
            &dir.join("old.jar.disabled"),
            &[(meta, r#"{"id":"leaf","version":"1.0"}"#)],
        );
        jar(
            &dir.join("server.jar.disabled"),
            &[(
                meta,
                r#"{"id":"leaf","version":"1.2","environment":"server"}"#,
            )],
        );
        let issues = || {
            list(game, Target::Fabric, "1.21.11", "0.16.14")
                .unwrap()
                .into_iter()
                .find(|m| m.filename == "seed.jar")
                .unwrap()
                .issues
        };
        assert_eq!(
            issues(),
            [ModIssue {
                id: "leaf".into(),
                constraint: ">=1.1 <2 || 3.x".into(),
                installed: None,
                disabled: None
            }]
        );
        let candidate = "Actual File.jar.disabled";
        jar(&dir.join(candidate), &[(meta, LEAF)]);
        assert_eq!(issues()[0].disabled.as_deref(), Some(candidate));
        let other = dir.join("other.jar");
        jar(
            &other,
            &[(
                meta,
                r#"{"id":"other","version":"1","depends":{"leaf":">=4"}}"#,
            )],
        );
        assert_eq!(issues()[0].disabled, None);
        assert!(enable_dependency(game, "1.21.11", "leaf", candidate, "0.16.14").is_err());
        assert!(dir.join(candidate).is_file());
        fs::remove_file(other).unwrap();
        enable_dependency(game, "1.21.11", "leaf", candidate, "0.16.14").unwrap();
        assert!(issues().is_empty());
        toggle(game, "Actual File.jar", Target::Fabric).unwrap();
        let alias = "replacement.jar.disabled";
        jar(
            &dir.join(alias),
            &[(
                meta,
                r#"{"id":"replacement","version":"3.1","provides":["leaf"]}"#,
            )],
        );
        assert_eq!(issues()[0].disabled, None);
        toggle(game, alias, Target::Fabric).unwrap();
        assert!(issues().is_empty());
        toggle(game, "replacement.jar", Target::Fabric).unwrap();
        toggle(game, "old.jar.disabled", Target::Fabric).unwrap();
        let wrong = issues();
        assert_eq!(wrong[0].installed.as_deref(), Some("1.0"));
        assert_eq!(wrong[0].disabled, None);
    }

    #[test]
    fn nested_providers_belong_to_the_outer_file_and_incomplete_scans_fail_open() {
        use std::io::Cursor;
        fn bundle(meta: &str, child: Option<&[u8]>) -> Vec<u8> {
            let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
            zip.start_file("fabric.mod.json", SimpleFileOptions::default())
                .unwrap();
            zip.write_all(meta.as_bytes()).unwrap();
            if let Some(bytes) = child {
                zip.start_file("libs/child.jar", SimpleFileOptions::default())
                    .unwrap();
                zip.write_all(bytes).unwrap();
            }
            zip.finish().unwrap().into_inner()
        }
        let root = tempfile::tempdir().unwrap();
        let game = root.path();
        let dir = directory(game, true).unwrap();
        let outer = r#"{"id":"outer","version":"1","jars":[{"file":"libs/child.jar"}]}"#;
        let inner = bundle(r#"{"id":"inner","version":"2","provides":["alias"]}"#, None);
        let middle = bundle(
            r#"{"id":"middle","version":"1","jars":[{"file":"libs/child.jar"}]}"#,
            Some(&inner),
        );
        let parent = bundle(outer, Some(&middle));
        fs::write(dir.join("pack.jar.disabled"), &parent).unwrap();
        jar(
            &dir.join("seed.jar"),
            &[(
                "fabric.mod.json",
                r#"{"id":"seed","version":"1","depends":{"alias":">=2","inner":"*","missing":"*","java":">=25"}}"#,
            )],
        );
        let issues = || {
            list(game, Target::Fabric, "1.21.11", "0.16.14")
                .unwrap()
                .into_iter()
                .find(|m| m.filename == "seed.jar")
                .unwrap()
                .issues
        };
        let disabled = issues();
        assert_eq!(disabled.len(), 4);
        assert!(
            disabled[..2]
                .iter()
                .all(|i| i.disabled.as_deref() == Some("pack.jar.disabled"))
        );
        toggle(game, "pack.jar.disabled", Target::Fabric).unwrap();
        assert_eq!(
            issues().iter().map(|i| i.id.as_str()).collect::<Vec<_>>(),
            ["java", "missing"]
        );
        let mut deep = parent;
        for _ in 0..3 {
            deep = bundle(outer, Some(&deep));
        }
        for unreadable in [deep, bundle(outer, Some(b"not a zip")), bundle(outer, None)] {
            fs::write(dir.join("pack.jar"), unreadable).unwrap();
            let uncertain = issues();
            assert_eq!(uncertain.len(), 1);
            assert_eq!(uncertain[0].id, "java");
        }
    }

    #[test]
    fn rejects_duplicate_ids_and_both_filename_states_without_overwriting() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("game");
        let source = root.path().join("leaf.jar");
        jar(&source, &[("fabric.mod.json", LEAF)]);
        import(&game, &source, Target::Fabric).unwrap();
        let before = fs::read(&source).unwrap();
        jar(
            &source,
            &[("fabric.mod.json", r#"{"id":"other","version":"2"}"#)],
        );
        assert!(import(&game, &source, Target::Fabric).is_err());
        toggle(&game, "leaf.jar", Target::Fabric).unwrap();
        assert!(import(&game, &source, Target::Fabric).is_err());
        let renamed = root.path().join("renamed.jar");
        jar(
            &renamed,
            &[("fabric.mod.json", r#"{"id":"leaf","version":"2"}"#)],
        );
        assert!(import(&game, &renamed, Target::Fabric).is_err());
        let active = game.join("mods/leaf.jar");
        fs::copy(&source, &active).unwrap();
        assert!(toggle(&game, "leaf.jar.disabled", Target::Fabric).is_err());
        assert!(toggle(&game, "leaf.jar", Target::Fabric).is_err());
        assert_eq!(
            fs::read(game.join("mods/leaf.jar.disabled")).unwrap(),
            before
        );
        assert_eq!(fs::read(active).unwrap(), fs::read(source).unwrap());
    }

    #[test]
    fn failed_imports_leave_no_partial_files() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("game");
        let source = root.path().join("bad.jar");
        fs::write(&source, "not a ZIP").unwrap();
        assert!(import(&game, &source, Target::Fabric).is_err());
        jar(&source, &[("nested/fabric.mod.json", LEAF)]);
        assert!(import(&game, &source, Target::Fabric).is_err());
        jar(&source, &[("fabric.mod.json", LEAF), ("../escape", "")]);
        assert!(import(&game, &source, Target::Fabric).is_err());
        for data in [
            "{",
            r#"{"id":"leaf"}"#,
            r#"{"schemaVersion":99,"id":"leaf","version":"1"}"#,
            r#"{"id":"Not Valid","version":"1"}"#,
            r#"{"id":"leaf","version":""}"#,
            &format!("{LEAF}{}", " ".repeat(1024 * 1024)),
        ] {
            jar(&source, &[("fabric.mod.json", data)]);
            assert!(import(&game, &source, Target::Fabric).is_err());
        }
        assert!(fs::read_dir(game.join("mods")).unwrap().next().is_none());
    }

    #[test]
    fn stale_log_tracks_installed_dependency_across_toggles() {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path();
        let issues = crate::requirements::parse(
            "Mod 'Seed' (seed) 1 requires any version of leaf, which is missing!",
        );
        assert!(enabled_versions(game, &issues).unwrap().is_empty());
        let dir = directory(game, true).unwrap();
        jar(&dir.join("not-the-id.jar"), &[("fabric.mod.json", LEAF)]);
        assert_eq!(enabled_versions(game, &issues).unwrap()["leaf"], "1.2");
        toggle(game, "not-the-id.jar", Target::Fabric).unwrap();
        assert!(enabled_versions(game, &issues).unwrap().is_empty());
    }

    #[test]
    fn broken_mod_can_be_isolated_but_not_reenabled() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path();
        let dir = directory(game, true).unwrap();
        fs::write(dir.join("bad.jar"), b"broken").unwrap();
        let rows = list(game, Target::Fabric, "1.21.11", "0.16.14").unwrap();
        assert!(rows[0].enabled && rows[0].version.is_empty());
        toggle(game, "bad.jar", Target::Fabric).unwrap();
        assert!(toggle(game, "bad.jar.disabled", Target::Fabric).is_err());
        let good = game.join("good.jar");
        jar(&good, &[("fabric.mod.json", LEAF)]);
        import(game, &good, Target::Fabric).unwrap();
        assert!(
            list(game, Target::Fabric, "1.21.11", "0.16.14")
                .unwrap()
                .iter()
                .any(|item| item.enabled && item.name == "Leaf")
        );
        assert_eq!(fs::read(dir.join("bad.jar.disabled")).unwrap(), b"broken");
    }

    #[test]
    fn toggle_cannot_address_other_files() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path();
        let dir = game.join("mods");
        fs::create_dir(&dir).unwrap();
        let outside = game.join("outside.jar");
        jar(&outside, &[("fabric.mod.json", LEAF)]);
        for name in [
            "../outside.jar",
            "..\\outside.jar",
            outside.to_str().unwrap(),
        ] {
            assert!(toggle(game, name, Target::Fabric).is_err());
        }
        for name in [".hidden.jar", "test.jar.disabled.disabled", "other.txt"] {
            fs::copy(&outside, dir.join(name)).unwrap();
            assert!(toggle(game, name, Target::Fabric).is_err());
            assert!(dir.join(name).exists());
        }
        assert!(outside.exists());
    }

    #[cfg(unix)]
    #[test]
    fn never_follows_links_or_replaces_a_dangling_target() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("game");
        let dir = game.join("mods");
        let outside = root.path().join("outside.jar");
        jar(&outside, &[("fabric.mod.json", LEAF)]);
        let link = root.path().join("link.jar");
        symlink(&outside, &link).unwrap();
        assert!(import(&game, &link, Target::Fabric).is_err());
        symlink(root.path(), &game).unwrap();
        assert!(import(&game, &outside, Target::Fabric).is_err());
        assert!(!root.path().join("mods").exists());
        fs::remove_file(&game).unwrap();
        fs::create_dir(&game).unwrap();
        symlink(root.path(), &dir).unwrap();
        assert!(list(&game, Target::Fabric, "1.21.11", "0.16.14").is_err());
        assert!(import(&game, &outside, Target::Fabric).is_err());
        assert!(toggle(&game, "outside.jar", Target::Fabric).is_err());
        fs::remove_file(&dir).unwrap();
        import(&game, &outside, Target::Fabric).unwrap();
        symlink(&outside, dir.join("linked.jar")).unwrap();
        assert!(list(&game, Target::Fabric, "1.21.11", "0.16.14").is_err());
        assert!(toggle(&game, "linked.jar", Target::Fabric).is_err());
        let target = dir.join("outside.jar.disabled");
        symlink(root.path().join("missing"), &target).unwrap();
        assert!(toggle(&game, "outside.jar", Target::Fabric).is_err());
        assert!(target.is_symlink());
        assert_eq!(
            fs::read(dir.join("outside.jar")).unwrap(),
            fs::read(outside).unwrap()
        );
    }
}
