use super::*;

#[cfg(test)]
mod tests;

#[derive(Debug)]
pub struct Profile {
    pub key: String,
    pub name: String,
    pub version: String,
    pub loader: Loader,
    pub format: &'static str,
    pub shared: bool,
    pub can_reuse: bool,
}

#[derive(Debug)]
pub(super) struct Candidate {
    pub key: String,
    pub name: String,
    pub version: String,
    pub loader: Loader,
    pub memory: Option<u32>,
    pub format: &'static str,
    pub game: PathBuf,
    pub descriptors: Vec<PathBuf>,
    pub shared: bool,
}

pub(super) fn safe_component(name: &str) -> bool {
    !name.contains('/') && crate::pack::validate_path(name, 1).is_ok()
}

pub(super) fn read_metadata(path: &Path) -> io::Result<String> {
    crate::preferences::checked_metadata(path)?;
    metadata_text(path, 4 * 1024 * 1024).map(|(text, _)| text)
}

struct Selection {
    profile: Profile,
    game: PathBuf,
    memory: Option<u32>,
    cache: Option<PathBuf>,
}

// Fingerprint the actual selection, not a launcher-provided profile key. No
// external identifier is used as a path or returned to the UI.
fn selection(source: &Path, row: Candidate, cache: Option<&Path>) -> io::Result<Selection> {
    let mut hash = DefaultHasher::new();
    (
        &row.key,
        row.format,
        &row.name,
        &row.version,
        row.loader.name(),
        row.loader.version(),
        row.shared,
        row.memory,
        &row.game,
        cache,
    )
        .hash(&mut hash);
    if row.name.trim().is_empty()
        || row.name.contains(char::is_control)
        || row.descriptors.is_empty()
    {
        return Err(io::Error::other("Incomplete launcher metadata"));
    }
    for path in row.descriptors.iter().chain([&row.game]) {
        let relative = path
            .strip_prefix(source)
            .map_err(|_| io::Error::other("External game directory"))?;
        if relative
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err(io::Error::other("Invalid game path"));
        }
        let stamp = Stamp::read(path)?;
        if path == &row.game && !stamp.directory {
            return Err(io::Error::other("Invalid game folder"));
        }
        path.hash(&mut hash);
        stamp.hash(&mut hash);
        for parent in relative.ancestors().skip(1) {
            Stamp::directory(&source.join(parent))?;
        }
    }
    Ok(Selection {
        profile: Profile {
            key: format!("{:016x}", hash.finish()),
            name: row.name,
            version: row.version,
            loader: row.loader,
            format: row.format,
            shared: row.shared,
            can_reuse: cache.is_some(),
        },
        game: row.game,
        memory: row.memory,
        cache: cache.map(Path::to_path_buf),
    })
}

fn discover(source: &Path) -> io::Result<Vec<Selection>> {
    let folder = Stamp::directory(source)?;
    let present = |name: &str| optional(&source.join(name)).map(|s| s.is_some());
    let mmc = present("mmc-pack.json")? || present("instance.cfg")?;
    let official =
        present("launcher_profiles.json")? || present("launcher_profiles_microsoft_store.json")?;
    let modrinth = present("profile.json")?;
    let local = local::candidates(source)?;
    if [mmc, official, modrinth, !local.is_empty()]
        .into_iter()
        .filter(|x| *x)
        .count()
        > 1
    {
        return Err(io::Error::other(
            "Ambiguous launcher metadata. Select a single instance folder.",
        ));
    }
    let (rows, cache) = if mmc {
        (
            mmc::candidates(source)?,
            source
                .parent()
                .filter(|p| p.ends_with("instances"))
                .and_then(Path::parent),
        )
    } else if official {
        (official::candidates(source)?, Some(source))
    } else if modrinth {
        (modrinth::candidates(source)?, None)
    } else {
        (local, None)
    };
    if rows.is_empty() {
        let hint = if official {
            "No recognized installed profile. Choose a fixed Minecraft version with unmodified metadata and a game directory inside the launcher root."
        } else {
            "Choose a supported instance with local version and isolation metadata. For database-only Modrinth profiles, export and import an .mrpack instead."
        };
        return Err(io::Error::other(hint));
    }
    let mut found = Vec::with_capacity(rows.len());
    for candidate in rows {
        let supported = match &candidate.loader {
            Loader::Forge(v) => crate::forge::pinned(&candidate.version, v),
            Loader::NeoForge(v) => crate::neo::valid_version(&candidate.version, v),
            Loader::Fabric(v) => crate::fabric::compatible(&candidate.version, v),
            Loader::Quilt(v) => manifest::java_major(&candidate.version)
                .is_some_and(|java| crate::quilt::compatible(java, v)),
            Loader::Vanilla => true,
        };
        if supported {
            found.push(selection(source, candidate, cache)?);
        }
    }
    if found.is_empty() {
        return Err(io::Error::other(
            "The selected game and loader combination is not supported",
        ));
    }
    folder.verify(source)?;
    found.sort_unstable_by(|a, b| {
        (&a.profile.name, &a.profile.key).cmp(&(&b.profile.name, &b.profile.key))
    });
    Ok(found)
}

pub fn profiles(source: &Path) -> Result<Vec<Profile>, String> {
    let source = source_path(source).map_err(message)?;
    Ok(discover(&source)
        .map_err(message)?
        .into_iter()
        .map(|s| s.profile)
        .collect())
}

fn choose(source: &Path, key: Option<&str>) -> Result<Selection, String> {
    let mut rows = discover(source).map_err(message)?;
    if let Some(key) = key {
        return rows
            .into_iter()
            .find(|s| s.profile.key == key)
            .ok_or_else(|| CHANGED.into());
    }
    if rows.len() != 1
        || rows[0].profile.shared
        || !matches!(rows[0].profile.loader, Loader::Vanilla | Loader::Fabric(_))
    {
        return Err("Select and review a launcher profile before importing".into());
    }
    Ok(rows.pop().unwrap())
}

fn snapshot(source: &Path, key: Option<&str>) -> Result<(Selection, Tree, String), String> {
    let selected = choose(source, key)?;
    let tree = Tree::scan(&selected.game, Contents::Instance).map_err(message)?;
    // World and backup trees are opaque: do not silently strip files belonging
    // to a save. Reject the import if an entire launcher was nested there.
    for (path, _) in &tree.entries {
        let name = path.file_name().unwrap_or_default();
        if [
            "launcher_accounts.json",
            "launcher_profiles.json",
            "launcher_profiles_microsoft_store.json",
            "accounts.json",
            "profilekeys",
            "authenticationDatabase.json",
            "accounts.dat",
        ]
        .iter()
        .any(|reserved| name.eq_ignore_ascii_case(reserved))
        {
            return Err("Launcher account data found inside the selected content. Separate it before importing.".into());
        }
    }
    let mut hash = DefaultHasher::new();
    tree.hash(&mut hash);
    let fingerprint = format!("{}:{:016x}", selected.profile.key, hash.finish());
    Ok((selected, tree, fingerprint))
}

pub fn inspect(source: &Path) -> Result<Review, String> {
    review(source, None)
}

pub fn inspect_profile(source: &Path, key: &str) -> Result<Review, String> {
    review(source, Some(key))
}

fn review(source: &Path, key: Option<&str>) -> Result<Review, String> {
    let source = source_path(source).map_err(message)?;
    let (selected, tree, fingerprint) = snapshot(&source, key)?;
    let profile = selected.profile;
    Ok(Review {
        fingerprint,
        name: profile.name,
        version: profile.version,
        fabric: matches!(profile.loader, Loader::Fabric(_)),
        files: tree.files,
        bytes: tree.bytes,
        loader: profile.loader.version().unwrap_or_default().to_owned(),
    })
}

// Check this before the bridge creates a storage lock, not just before copying.
pub fn validate_destination(root: &Path, source: &Path) -> Result<(), String> {
    let source = source_path(source).map_err(message)?;
    separate(&source, root).map_err(message)
}

pub fn import(root: &Path, source: &Path, name: String, review: &str) -> Result<Instance, String> {
    import_selected(root, source, name, review, false)
}

pub fn import_selected(
    root: &Path,
    source: &Path,
    name: String,
    review: &str,
    reuse: bool,
) -> Result<Instance, String> {
    import_with(root, source, name, review, reuse, crate::prepare_instance)
}

pub(super) fn import_with(
    root: &Path,
    source: &Path,
    name: String,
    review: &str,
    reuse: bool,
    prepare: impl FnOnce(&Path, &str, &Loader) -> Result<(), String>,
) -> Result<Instance, String> {
    let source = source_path(source).map_err(message)?;
    separate(&source, root).map_err(message)?;
    let (key, _) = review.split_once(':').ok_or(CHANGED)?;
    let (selected, tree, fingerprint) = snapshot(&source, Some(key))?;
    if fingerprint != review {
        return Err(CHANGED.into());
    }
    let profile = selected.profile;
    if reuse && selected.cache.is_none() {
        return Err("No verified shared cache for this profile. Disable resource reuse.".into());
    }
    directory(root).map_err(message)?;
    let games = runtime::games_root(root)?;
    separate(&source, &games).map_err(message)?;
    let memory = selected
        .memory
        .unwrap_or(crate::preferences::load(root)?.memory_mb);
    publish(
        root,
        &games,
        &selected.game,
        &tree,
        None,
        |stage| {
            let row =
                library::create_with_memory(stage, name, profile.version, profile.loader, memory)?;
            if reuse && let Some(cache) = selected.cache {
                let _lock = runtime::lock(root)?;
                let fabric = if let Loader::Fabric(v) = &row.loader {
                    Some(v.as_str())
                } else {
                    None
                };
                crate::reuse::reuse(root, &cache, &row.version, fabric)?;
            }
            prepare(&root.join("runtime"), &row.version, &row.loader)?;
            Ok(row)
        },
        || {
            choose(&source, Some(key))
                .map(|_| ())
                .map_err(io::Error::other)
        },
    )
}
