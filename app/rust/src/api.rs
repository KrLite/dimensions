use crate::frb_generated::StreamSink;
use dimensions_core::{
    accounts, assets, curseforge, library, migration, modrinth, mods, network, pack, preferences,
    removal,
    runtime::{self, Phase},
    server_book, world_index, worlds,
};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
};

fn data(preview: bool) -> Result<PathBuf, String> {
    dirs::data_local_dir()
        .map(|path| {
            path.join(if preview {
                "Dimensions Preview"
            } else {
                "Dimensions"
            })
        })
        .ok_or_else(|| "Cannot locate application data".into())
}

// Keep published game paths stable while the launcher or an importer uses them.
fn storage(root: &Path, exclusive: bool) -> Result<fs::File, String> {
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let file = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("storage.lock"))
        .map_err(|e| e.to_string())?;
    let result = if exclusive {
        file.try_lock()
    } else {
        file.try_lock_shared()
    };
    result
        .map_err(|_| "Game storage is in use. Finish active tasks before moving it.".to_string())?;
    #[cfg(windows)]
    if exclusive {
        runtime::check_storage(root)?;
    }
    Ok(file)
}

pub struct RecentProject {
    pub root: String,
    pub java_home: String,
    pub tasks: Vec<String>,
}

pub fn recent_projects(preview: bool) -> Result<Vec<RecentProject>, String> {
    Ok(dimensions_core::projects::list(&data(preview)?)?
        .into_iter()
        .map(|p| RecentProject {
            root: p.root,
            java_home: p.java_home,
            tasks: p.tasks,
        })
        .collect())
}

pub fn remember_project(
    preview: bool,
    root: String,
    java_home: String,
    task: String,
) -> Result<(), String> {
    dimensions_core::projects::remember(&data(preview)?, root, java_home, task)
}

pub fn forget_project(preview: bool, root: String) -> Result<(), String> {
    dimensions_core::projects::forget(&data(preview)?, root)
}

pub struct GradleProject {
    pub root: String,
    pub name: String,
    pub environments: Vec<String>,
    pub wrapper: String,
}

pub fn inspect_project(path: String) -> Result<GradleProject, String> {
    let project = dimensions_core::gradle_project::inspect(Path::new(&path))?;
    let wrapper = dimensions_core::gradle::wrapper_id(&project.root)?;
    Ok(GradleProject {
        root: project.root.to_string_lossy().into_owned(),
        name: project.name,
        environments: project.environments,
        wrapper,
    })
}

pub fn start_gradle(
    root: String,
    task: String,
    java_home: String,
    wrapper: String,
) -> Result<String, String> {
    dimensions_core::gradle::start(Path::new(&root), &task, Path::new(&java_home), &wrapper)
}

pub struct GradleStatus {
    pub finished: bool,
    pub success: bool,
    pub cancelled: bool,
    pub output: String,
    pub tasks: Vec<String>,
    pub culprit: i32,
    pub advice: String,
    pub diagnostic_code: Option<String>,
}

pub fn gradle_status(id: String) -> Result<GradleStatus, String> {
    let job = dimensions_core::gradle::status(&id)?;
    Ok(GradleStatus {
        finished: job.finished,
        success: job.success,
        cancelled: job.cancelled,
        output: job.output,
        tasks: job.tasks,
        culprit: job.culprit,
        advice: job.advice,
        diagnostic_code: job.diagnostic_code.map(str::to_owned),
    })
}

pub fn cancel_gradle(id: String) -> Result<(), String> {
    dimensions_core::gradle::cancel(&id)
}

pub struct JavaRuntimeSetting {
    pub major: u32,
    pub path: String,
}

pub fn java_runtime_major(path: String) -> Result<u32, String> {
    preferences::runtime_major(Path::new(&path))
}

pub struct AppSettings {
    pub app_icon: String,
    pub dark_app_icon: String,
    pub use_dark_app_icon: bool,
    pub language: String,
    pub appearance: String,
    pub motion: String,
    pub memory_mb: u32,
    pub java_runtimes: Vec<JavaRuntimeSetting>,
    pub games: String,
}

pub fn settings_get(preview: bool) -> Result<AppSettings, String> {
    let root = data(preview)?;
    // The instance and session readers can create lock files later in startup.
    network::mirror(&root)?;
    let value = preferences::load(&root)?;
    Ok(AppSettings {
        app_icon: value.app_icon,
        dark_app_icon: value.dark_app_icon,
        use_dark_app_icon: value.use_dark_app_icon,
        language: value.language,
        appearance: value.appearance,
        motion: value.motion,
        memory_mb: value.memory_mb,
        java_runtimes: preferences::runtime_settings(&root.join("runtime"), value.java_runtimes)
            .into_iter()
            .map(|v| JavaRuntimeSetting {
                major: v.major,
                path: v.path,
            })
            .collect(),
        games: value.games,
    })
}

pub fn settings_save(preview: bool, value: AppSettings) -> Result<(), String> {
    let root = data(preview)?;
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let _configuration = fs::File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("settings.lock"))
        .map_err(|e| e.to_string())?;
    _configuration
        .try_lock()
        .map_err(|_| "Another settings change is in progress")?;
    let _lock = storage(&root, preferences::load(&root)?.games != value.games)?;
    preferences::save(
        &root,
        preferences::Preferences {
            app_icon: value.app_icon,
            dark_app_icon: value.dark_app_icon,
            use_dark_app_icon: value.use_dark_app_icon,
            language: value.language,
            appearance: value.appearance,
            motion: value.motion,
            memory_mb: value.memory_mb,
            java_runtimes: value
                .java_runtimes
                .into_iter()
                .map(|v| preferences::JavaRuntimeSetting {
                    major: v.major,
                    path: v.path,
                })
                .collect(),
            games: value.games,
        },
    )
}

pub struct DownloadSettings {
    pub proxy: String,
    pub offline: bool,
}

pub fn download_settings(preview: bool) -> Result<DownloadSettings, String> {
    let value = network::load(&data(preview)?)?;
    Ok(DownloadSettings {
        proxy: value.proxy,
        offline: value.offline,
    })
}

pub fn save_download_settings(preview: bool, value: DownloadSettings) -> Result<(), String> {
    network::save(
        &data(preview)?,
        network::Settings {
            proxy: value.proxy,
            offline: value.offline,
        },
    )
}

pub fn download_cache_bytes(preview: bool) -> Result<u64, String> {
    network::cache_size(&data(preview)?)
}

pub struct LauncherProfile {
    pub key: String,
    pub name: String,
    pub format: String,
    pub version: String,
    pub loader: String,
    pub loader_version: String,
    pub shared: bool,
    pub can_reuse: bool,
}

pub fn launcher_profiles(source: String) -> Result<Vec<LauncherProfile>, String> {
    Ok(migration::profiles(Path::new(&source))?
        .into_iter()
        .map(|p| LauncherProfile {
            key: p.key,
            name: p.name,
            format: p.format.into(),
            version: p.version,
            loader: p.loader.name().into(),
            loader_version: p.loader.version().unwrap_or_default().into(),
            shared: p.shared,
            can_reuse: p.can_reuse,
        })
        .collect())
}

pub fn inspect_launcher_profile(source: String, key: String) -> Result<MigrationReview, String> {
    migration::inspect_profile(Path::new(&source), &key).map(migration_review)
}

pub struct MigrationReview {
    pub fingerprint: String,
    pub name: String,
    pub version: String,
    pub fabric: bool,
    pub loader: String,
    pub files: u32,
    pub bytes: i64,
}

pub fn inspect_launcher(source: String) -> Result<MigrationReview, String> {
    migration::inspect(Path::new(&source)).map(migration_review)
}

fn migration_review(review: migration::Review) -> MigrationReview {
    MigrationReview {
        fingerprint: review.fingerprint,
        name: review.name,
        version: review.version,
        fabric: review.fabric,
        loader: review.loader,
        files: review.files,
        bytes: review.bytes as i64,
    }
}

pub fn import_launcher(
    preview: bool,
    source: String,
    name: String,
    reuse: bool,
    fingerprint: String,
) -> Result<Instance, String> {
    let root = data(preview)?;
    let source = Path::new(&source);
    migration::validate_destination(&root, source)?;
    let _stable = storage(&root, false)?;
    network::with_settings(&root, || {
        migration::import_selected(&root, source, name, &fingerprint, reuse)
            .map(|row| instance(&root, row))
    })
}

pub fn batch_archive(preview: bool, ids: Vec<String>, archived: bool) -> Result<(), String> {
    archive_instances(&data(preview)?, &ids, archived)
}

fn archive_instances(root: &Path, ids: &[String], archived: bool) -> Result<(), String> {
    let _stable = storage(root, false)?;
    let mut locks = Vec::new();
    if archived {
        for id in ids.iter().collect::<std::collections::BTreeSet<_>>() {
            locks.push(runtime::instance_lock(root, id)?);
        }
    }
    library::batch_archive(&root.join("instances"), ids, archived)
}

pub fn copy_instance(preview: bool, id: String, name: String) -> Result<Instance, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    migration::duplicate(&root, &id, name).map(|row| instance(&root, row))
}

pub struct Instance {
    pub id: String,
    pub name: String,
    pub version: String,
    pub loader: String,
    pub loader_version: Option<String>,
    pub archived: bool,
    pub pinned: bool,
    pub memory_mb: u32,
    pub last_played: i64,
    pub cover_path: Option<String>,
    pub server: Option<String>,
}
fn instance(root: &Path, value: library::Instance) -> Instance {
    let cover = root.join("covers").join(&value.id);
    Instance {
        server: None,
        id: value.id,
        name: value.name,
        version: value.version,
        loader: value.loader.name().into(),
        loader_version: value.loader.version().map(String::from),
        archived: value.archived,
        pinned: value.pinned,
        memory_mb: value.memory_mb,
        last_played: value.last_played as i64,
        cover_path: cover
            .is_file()
            .then(|| cover.to_string_lossy().into_owned()),
    }
}
pub struct RunningGame {
    pub id: String,
    pub pid: u32,
    pub started: i64,
    pub demo: bool,
}

pub fn awaiting_game_exit(preview: bool, id: String) -> Result<bool, String> {
    Ok(runtime::awaiting_exit(&data(preview)?, &id))
}

pub fn running_games(preview: bool) -> Result<Vec<RunningGame>, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    Ok(runtime::sessions(&root)?
        .into_iter()
        .map(|game| RunningGame {
            id: game.id,
            pid: game.pid,
            started: game.started,
            demo: game.demo,
        })
        .collect())
}

pub struct ResourceLibrary {
    pub instances: Vec<Instance>,
    pub worlds: Vec<LibraryWorld>,
    pub servers: Vec<LibraryServer>,
}

pub struct LibraryWorld {
    pub id: String,
    pub instance_id: String,
    pub folder: String,
    pub name: String,
    pub modified: i64,
    pub independent: bool,
    pub default_instance: Option<String>,
    pub last_instance: Option<String>,
    pub icon: Option<String>,
}

pub struct LibraryServer {
    pub id: String,
    pub name: String,
    pub address: String,
    pub instance_id: Option<String>,
    pub account_id: Option<String>,
    pub sources: Vec<String>,
    pub online: Option<bool>,
}

pub struct ServerTarget {
    pub instance_id: String,
    pub account_id: String,
    pub address: String,
}

fn server_entry(s: server_book::Entry) -> LibraryServer {
    LibraryServer {
        id: s.id,
        name: s.name,
        address: s.address,
        instance_id: s.instance_id,
        account_id: s.account_id,
        sources: s.sources,
        online: s.online,
    }
}

fn active_instances(root: &Path) -> Result<Vec<library::Instance>, String> {
    let mut rows = library::list(&root.join("instances"))?;
    rows.retain(|row| !row.archived && matches!(migration::development(root, row), Ok(None)));
    Ok(rows)
}

fn read_library(root: &Path) -> Result<ResourceLibrary, String> {
    // On untouched libraries there may not be a storage lock yet. Detect its
    // first creation instead of creating files during a read-only refresh.
    let lock = root.join("storage.lock");
    let guard = match fs::File::open(&lock) {
        Ok(file) => {
            file.try_lock_shared()
                .map_err(|_| "Game storage is moving")?;
            Some(file)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    let rows = active_instances(root)?;
    let worlds = world_index::list(root, &rows)?
        .into_iter()
        .map(|w| LibraryWorld {
            id: w.id,
            instance_id: w.instance_id,
            folder: w.folder,
            name: w.name,
            modified: w.modified,
            independent: w.independent,
            default_instance: w.default_instance,
            last_instance: w.last_instance,
            icon: w.icon,
        })
        .collect();
    let servers = server_book::list(root, &rows)?
        .into_iter()
        .map(server_entry)
        .collect();
    if guard.is_none() && lock.try_exists().map_err(|e| e.to_string())? {
        return Err("Game storage changed. Refresh the library.".into());
    }
    Ok(ResourceLibrary {
        instances: rows.into_iter().map(|row| instance(root, row)).collect(),
        worlds,
        servers,
    })
}

pub fn resource_library(preview: bool) -> Result<ResourceLibrary, String> {
    read_library(&data(preview)?)
}

pub fn refresh_library_worlds(preview: bool) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    world_index::refresh(&root, &active_instances(&root)?)
}

pub fn configure_library_world(
    preview: bool,
    id: String,
    independent: bool,
    default_instance: Option<String>,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    world_index::configure(&root, &id, independent, default_instance)
}

pub struct WorldTarget {
    pub instance_id: String,
    pub world_id: String,
    pub folder: String,
    pub direct: bool,
    pub requires_copy: bool,
}

fn world_target(w: world_index::WorldTarget) -> WorldTarget {
    WorldTarget {
        instance_id: w.instance_id,
        world_id: w.world_id,
        folder: w.folder,
        direct: w.direct,
        requires_copy: w.requires_copy,
    }
}

pub fn resolve_library_world(
    preview: bool,
    id: String,
    instance_id: Option<String>,
) -> Result<WorldTarget, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    world_index::resolve(&root, &id, instance_id.as_deref()).map(world_target)
}

pub fn copy_library_world(
    preview: bool,
    id: String,
    instance_id: String,
) -> Result<WorldTarget, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    world_index::copy_to(&root, &id, &instance_id).map(world_target)
}

pub struct RecentPlay {
    pub instance_id: String,
    pub world_id: Option<String>,
    pub server_id: Option<String>,
}

pub fn recent_play(preview: bool) -> Result<Option<RecentPlay>, String> {
    let root = data(preview)?;
    Ok(runtime::recent_play(&root)?.map(|p| RecentPlay {
        instance_id: p.instance_id,
        world_id: p.world_id,
        server_id: p.server_id,
    }))
}

pub struct RemovalWorld {
    pub id: String,
    pub name: String,
    pub folder: String,
    pub independent: bool,
}

pub struct RemovalPreview {
    pub instance_id: String,
    pub name: String,
    pub target: Option<String>,
    pub worlds: Vec<RemovalWorld>,
    pub fingerprint: String,
}

pub struct MigratedWorld {
    pub source_id: String,
    pub id: String,
    pub folder: String,
    pub sha256: String,
}

pub struct RemovalReceipt {
    pub removal_id: String,
    pub preview: RemovalPreview,
    pub copies: Vec<MigratedWorld>,
}

fn removal_preview(p: removal::Preview) -> RemovalPreview {
    RemovalPreview {
        instance_id: p.instance_id,
        name: p.name,
        target: p.target,
        fingerprint: p.fingerprint,
        worlds: p
            .worlds
            .into_iter()
            .map(|w| RemovalWorld {
                id: w.id,
                name: w.name,
                folder: w.folder,
                independent: w.independent,
            })
            .collect(),
    }
}

fn receipt(r: removal::Receipt) -> RemovalReceipt {
    RemovalReceipt {
        removal_id: r.removal_id,
        preview: removal_preview(r.preview),
        copies: r
            .copies
            .into_iter()
            .map(|w| MigratedWorld {
                source_id: w.source_id,
                id: w.id,
                folder: w.folder,
                sha256: w.sha256,
            })
            .collect(),
    }
}

pub fn preview_instance_removal(
    preview: bool,
    id: String,
    target: Option<String>,
) -> Result<RemovalPreview, String> {
    removal::preview(&data(preview)?, &id, target.as_deref()).map(removal_preview)
}

pub fn confirm_instance_removal(
    preview: bool,
    id: String,
    target: Option<String>,
    fingerprint: String,
    confirmed_private: Vec<String>,
) -> Result<RemovalReceipt, String> {
    removal::confirm(
        &data(preview)?,
        &id,
        target.as_deref(),
        &fingerprint,
        &confirmed_private,
    )
    .map(receipt)
}

pub fn removed_instances(preview: bool) -> Result<Vec<RemovalReceipt>, String> {
    Ok(removal::removed(&data(preview)?)?
        .into_iter()
        .map(receipt)
        .collect())
}

pub fn restore_removed_instance(
    preview: bool,
    removal_id: String,
) -> Result<RemovalReceipt, String> {
    removal::restore(&data(preview)?, &removal_id).map(receipt)
}

pub fn backup_world_external(
    preview: bool,
    id: String,
    folder: String,
    directory: String,
) -> Result<String, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _instance = runtime::instance_lock(&root, &id)?;
    worlds::backup_external(&world_game(&root, &id)?, &folder, Path::new(&directory))
}

pub fn restore_world_external(
    preview: bool,
    id: String,
    directory: String,
) -> Result<String, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _instance = runtime::instance_lock(&root, &id)?;
    worlds::restore_external(&world_game(&root, &id)?, Path::new(&directory))
}

pub fn save_library_server(
    preview: bool,
    id: Option<String>,
    name: String,
    address: String,
    instance_id: Option<String>,
    account_id: Option<String>,
) -> Result<LibraryServer, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    server_book::save(&root, id.as_deref(), name, address, instance_id, account_id)
        .map(server_entry)
}

pub fn remove_library_server(preview: bool, id: String) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    server_book::remove(&root, &id)
}

pub fn resolve_library_server(
    preview: bool,
    id: String,
    instance_id: Option<String>,
    account_id: Option<String>,
) -> Result<ServerTarget, String> {
    let root = data(preview)?;
    let target = server_book::resolve(&root, &id, instance_id.as_deref(), account_id.as_deref())?;
    if accounts::list(&root)?.selected.as_deref() != Some(&target.account_id) {
        return Err("Select this server's account before joining, or choose a different account for this session.".into());
    }
    Ok(ServerTarget {
        instance_id: target.instance_id,
        account_id: target.account_id,
        address: target.address,
    })
}

pub fn list_instances(preview: bool) -> Result<Vec<Instance>, String> {
    instances_by_kind(&data(preview)?, false)
}
pub fn development_instances(preview: bool) -> Result<Vec<Instance>, String> {
    instances_by_kind(&data(preview)?, true)
}
pub fn create_development(
    id: String,
    preview: bool,
    count: u32,
    memory: u32,
    server: Option<String>,
) -> Result<Vec<Instance>, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    Ok(
        migration::develop(&root, &id, count, memory, server.as_deref())?
            .into_iter()
            .map(|v| Instance {
                server: server.clone(),
                ..instance(&root, v)
            })
            .collect(),
    )
}
pub fn discard_development(id: String, preview: bool) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    migration::discard(&root, &id)
}
pub fn physical_memory_mb() -> u32 {
    dimensions_core::runtime_memory_mb()
}
fn instances_by_kind(root: &Path, development: bool) -> Result<Vec<Instance>, String> {
    let mut rows = Vec::new();
    for row in library::list(&root.join("instances"))? {
        // Quarantine an unreadable player without promoting it to the regular library.
        let Ok(marker) = migration::development(root, &row) else {
            continue;
        };
        if marker.is_some() == development {
            rows.push(Instance {
                server: marker.and_then(|(_, server)| server),
                ..instance(root, row)
            });
        }
    }
    Ok(rows)
}
pub struct GameVersion {
    pub id: String,
    pub kind: String,
    pub supported: bool,
}
pub fn game_versions(preview: bool, refresh: bool) -> Result<Vec<GameVersion>, String> {
    use dimensions_core::manifest;
    let root = data(preview)?;
    let cache = root.join("runtime");
    let rows = network::with_settings(&root, || {
        if refresh {
            manifest::catalog(&cache, true)
        } else {
            let local = manifest::catalog(&cache, false)?;
            if local.len() <= 3 {
                Ok(manifest::catalog(&cache, true).unwrap_or(local))
            } else {
                Ok(local)
            }
        }
    })?;
    Ok(rows
        .into_iter()
        .map(|v| GameVersion {
            id: v.id,
            kind: v.kind,
            supported: v.supported,
        })
        .collect())
}
pub fn loader_versions(preview: bool, game: String, loader: String) -> Result<Vec<String>, String> {
    let root = data(preview)?;
    network::with_settings(&root, || {
        dimensions_core::loader_versions(&root.join("runtime"), &game, &loader)
    })
}
fn selected_loader(loader: &str, version: Option<String>) -> Result<library::Loader, String> {
    use library::Loader;
    match (loader, version) {
        ("Vanilla", None) => Ok(Loader::Vanilla),
        ("Fabric", Some(v)) => Ok(Loader::Fabric(v)),
        ("NeoForge", Some(v)) => Ok(Loader::NeoForge(v)),
        ("Quilt", Some(v)) => Ok(Loader::Quilt(v)),
        ("Forge", Some(v)) => Ok(Loader::Forge(v)),
        _ => Err("Select a compatible loader version".into()),
    }
}

pub fn change_instance_version(
    id: String,
    version: String,
    loader: String,
    loader_version: Option<String>,
    preview: bool,
) -> Result<Instance, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let loader = selected_loader(&loader, loader_version)?;
    network::with_settings(&root, || {
        library::change_version(&root, &id, version, loader)
    })
    .map(|v| instance(&root, v))
}

pub fn copy_instance_with_version(
    id: String,
    name: String,
    version: String,
    loader: String,
    loader_version: Option<String>,
    preview: bool,
) -> Result<Instance, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let loader = selected_loader(&loader, loader_version)?;
    network::with_settings(&root, || {
        migration::duplicate_as(&root, &id, name, Some((version, loader)))
    })
    .map(|v| instance(&root, v))
}

pub fn can_undo_instance_version(id: String, preview: bool) -> Result<bool, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    library::can_undo_version(&root, &id)
}

pub fn undo_instance_version(id: String, preview: bool) -> Result<Instance, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    network::with_settings(&root, || library::undo_version(&root, &id)).map(|v| instance(&root, v))
}

pub struct InstanceLayout {
    pub id: String,
    pub icon: Option<String>,
    pub group: String,
    pub template: bool,
}

pub fn instance_layouts(preview: bool) -> Result<Vec<InstanceLayout>, String> {
    let root = data(preview)?;
    Ok(library::list(&root.join("instances"))?
        .into_iter()
        .filter_map(|row| {
            matches!(migration::development(&root, &row), Ok(None)).then_some(InstanceLayout {
                id: row.id,
                icon: row.icon,
                group: row.group,
                template: row.template,
            })
        })
        .collect())
}

pub fn group_instances(preview: bool, ids: Vec<String>, group: String) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    library::organize(&root, &ids, &group)
}

pub fn set_instance_template(preview: bool, id: String, template: bool) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    library::set_template(&root, &id, template)
}

pub fn create_from_template(preview: bool, id: String, name: String) -> Result<Instance, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    migration::from_template(&root, &id, name).map(|row| instance(&root, row))
}

pub struct LaunchSettings {
    pub width: u32,
    pub height: u32,
    pub fullscreen: bool,
    pub min_memory_mb: u32,
}

pub fn instance_launch_settings(preview: bool, id: String) -> Result<LaunchSettings, String> {
    let value = runtime::instance(&data(preview)?, &id)?.launch;
    Ok(LaunchSettings {
        width: value.width,
        height: value.height,
        fullscreen: value.fullscreen,
        min_memory_mb: value.min_memory_mb,
    })
}

pub fn save_instance_launch_settings(
    preview: bool,
    id: String,
    value: LaunchSettings,
) -> Result<(), String> {
    library::save_launch(
        &data(preview)?,
        &id,
        library::LaunchSettings {
            width: value.width,
            height: value.height,
            fullscreen: value.fullscreen,
            min_memory_mb: value.min_memory_mb,
        },
    )
}

pub struct InstanceJava {
    pub major: u32,
    pub java_path: String,
    pub jvm_args: Vec<String>,
}

pub fn instance_java(id: String, preview: bool) -> Result<InstanceJava, String> {
    let row = runtime::instance(&data(preview)?, &id)?;
    Ok(InstanceJava {
        major: dimensions_core::manifest::java_major(&row.version)
            .ok_or("Unsupported Minecraft version")?,
        java_path: row.java.path,
        jvm_args: row.java.args,
    })
}

pub fn save_instance_java(
    id: String,
    preview: bool,
    java_path: String,
    jvm_args: Vec<String>,
) -> Result<(), String> {
    library::save_java(
        &data(preview)?,
        &id,
        library::JavaSettings {
            path: java_path,
            args: jvm_args,
        },
    )
}

pub fn store_instance_icon(preview: bool, png: Vec<u8>) -> Result<String, String> {
    library::store_instance_icon(&data(preview)?, &png)
}

pub fn instance_icon_bytes(preview: bool, icon: String) -> Result<Vec<u8>, String> {
    library::instance_icon_bytes(&data(preview)?, &icon)
}

pub fn create_instance(
    name: String,
    version: String,
    loader: String,
    loader_version: Option<String>,
    preview: bool,
    icon: Option<String>,
    group: Option<String>,
) -> Result<Instance, String> {
    let root = data(preview)?;
    let loader = selected_loader(&loader, loader_version)?;
    network::with_settings(&root, || {
        dimensions_core::prepare_instance(&root.join("runtime"), &version, &loader)
    })?;
    library::create_with_layout(
        &root.join("instances"),
        name,
        version,
        loader,
        preferences::load(&root)?.memory_mb,
        icon,
        group,
    )
    .map(|v| instance(&root, v))
}
pub fn update_instance(
    id: String,
    name: String,
    memory_mb: u32,
    archived: bool,
    pinned: bool,
    preview: bool,
) -> Result<Instance, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _lock = if archived {
        Some(runtime::instance_lock(&root, &id)?)
    } else {
        None
    };
    library::update(
        &root.join("instances"),
        &id,
        name,
        memory_mb,
        archived,
        pinned,
    )
    .map(|v| instance(&root, v))
}
pub fn duplicate_instance(id: String, name: String, preview: bool) -> Result<Instance, String> {
    let root = data(preview)?;
    library::duplicate(&root.join("instances"), &id, name).map(|v| instance(&root, v))
}

pub fn set_cover(preview: bool, id: String, path: Option<String>) -> Result<(), String> {
    let root = data(preview)?;
    runtime::instance(&root, &id)?;
    let dir = root.join("covers");
    let target = dir.join(&id);
    if let Some(source) = path {
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let mut input = fs::File::open(source).map_err(|e| e.to_string())?;
        let meta = input.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.len() > 32 * 1024 * 1024 {
            return Err("Choose an image smaller than 32 MB".into());
        }
        let mut out = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        std::io::copy(&mut input, &mut out).map_err(|e| e.to_string())?;
        out.persist(target).map_err(|e| e.to_string())?;
    } else if target.exists() {
        fs::remove_file(target).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub struct Profile {
    pub id: String,
    pub name: String,
    pub selected: bool,
    pub local: bool,
}
fn profiles(list: accounts::Accounts) -> Vec<Profile> {
    list.profiles
        .into_iter()
        .map(|p| Profile {
            selected: list.selected.as_ref() == Some(&p.id),
            local: accounts::is_local(&p.id),
            name: p.name,
            id: p.id,
        })
        .collect()
}
fn skin_path(path: PathBuf) -> Result<String, String> {
    path.into_os_string()
        .into_string()
        .map_err(|_| "Invalid skin path".into())
}

pub struct OfflineSkin {
    pub name: String,
    pub slim: bool,
    pub path: Option<String>,
}

fn offline_appearance(skin: accounts::OfflineSkin) -> Result<OfflineSkin, String> {
    Ok(OfflineSkin {
        name: skin.name,
        slim: skin.slim,
        path: skin.path.map(skin_path).transpose()?,
    })
}

pub fn offline_skin(preview: bool, id: String) -> Result<OfflineSkin, String> {
    accounts::offline_skin(&data(preview)?, &id).and_then(offline_appearance)
}

pub fn set_offline_skin(
    preview: bool,
    id: String,
    name: String,
    slim: bool,
    path: Option<String>,
) -> Result<OfflineSkin, String> {
    accounts::set_offline_skin(
        &data(preview)?,
        &id,
        &name,
        slim,
        path.as_deref().map(Path::new),
    )
    .and_then(offline_appearance)
}

pub fn account_skin(preview: bool, id: String) -> Result<Option<String>, String> {
    let root = data(preview)?;
    network::with_settings(&root, || accounts::skin(&root, &id))?
        .map(skin_path)
        .transpose()
}

pub fn import_account_skin(preview: bool, id: String, path: String) -> Result<String, String> {
    accounts::import_skin(&data(preview)?, &id, Path::new(&path)).and_then(skin_path)
}

pub fn accounts_list(preview: bool) -> Result<Vec<Profile>, String> {
    accounts::list(&data(preview)?).map(profiles)
}
pub fn create_offline_account(preview: bool, name: String) -> Result<Vec<Profile>, String> {
    accounts::create_local(&data(preview)?, name).map(profiles)
}
pub fn sign_in(preview: bool) -> Result<Vec<Profile>, String> {
    accounts::sign_in(&data(preview)?).map(profiles)
}
pub fn cancel_login() {
    accounts::cancel();
}
pub fn choose_profile(preview: bool, id: String, remove: bool) -> Result<Vec<Profile>, String> {
    accounts::select(&data(preview)?, &id, remove).map(profiles)
}

pub enum Stage {
    Metadata,
    Java,
    Libraries,
    Assets,
    Authorizing,
    Starting,
    Running,
}
pub struct Progress {
    pub stage: Stage,
    pub verified: u32,
    pub total: u32,
    pub remaining: i64,
    pub speed: i64,
    pub pid: u32,
}
static PREPARING: Mutex<Option<(String, std::sync::Arc<AtomicBool>)>> = Mutex::new(None);

pub fn panorama(version: String, preview: bool) -> Result<Vec<String>, String> {
    let root = data(preview)?;
    network::with_settings(&root, || dimensions_core::panorama::load(&root, &version))
}

pub fn cancel_launch(id: String) -> bool {
    let state = PREPARING.lock().unwrap();
    if let Some((owner, flag)) = state.as_ref() {
        if owner == &id {
            flag.store(true, Ordering::Release);
            return true;
        }
    }
    false
}

#[expect(
    clippy::too_many_arguments,
    reason = "FRB exposes individual launch options as Dart named arguments"
)]
pub fn launch(
    id: String,
    preview: bool,
    account: Option<String>,
    demo: bool,
    offline: bool,
    mirror: bool,
    server: Option<String>,
    world_id: Option<String>,
    sink: StreamSink<Progress>,
) {
    // The bridge pool can be as small as two workers. Waiting for the JVM
    // there would starve log reads, cancellation and subsequent launches.
    let mut state = PREPARING.lock().unwrap();
    if state.is_some() {
        let _ = sink.add_error("A game or installation is already active".to_owned());
        return;
    }
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    *state = Some((id.clone(), cancel.clone()));
    let sink = std::sync::Arc::new(sink);
    let errors = sink.clone();
    let result = std::thread::Builder::new()
        .name("Minecraft session".into())
        .spawn(move || {
            let result = launch_mode(account.as_deref(), demo, offline).and_then(|mode| {
                run(
                    id,
                    preview,
                    mode,
                    mirror,
                    &sink,
                    &cancel,
                    runtime::Destination {
                        server: server.as_deref(),
                        world_id: world_id.as_deref(),
                    },
                )
            });
            let mut guard = PREPARING.lock().unwrap();
            if guard
                .as_ref()
                .is_some_and(|(_, flag)| std::sync::Arc::ptr_eq(flag, &cancel))
            {
                *guard = None;
            }
            drop(guard);
            if let Err(error) = result {
                let _ = sink.add_error(error);
            }
        });
    if let Err(error) = result {
        *state = None;
        let _ = errors.add_error(error.to_string());
    }
}
fn launch_mode(
    account: Option<&str>,
    demo: bool,
    offline: bool,
) -> Result<runtime::Launch<'_>, String> {
    use runtime::Launch;
    match (account, demo, offline) {
        (Some(id), false, true) => Ok(Launch::Offline(id)),
        (Some(id), false, false) => Ok(Launch::account(id)),
        (None, true, false) => Ok(Launch::Demo),
        (None, false, false) => Ok(Launch::Verify),
        _ => Err("Invalid launch mode or missing account".into()),
    }
}

#[test]
fn offline_never_falls_back_to_another_mode() {
    assert!(matches!(
        launch_mode(Some("owner"), false, true),
        Ok(runtime::Launch::Offline("owner"))
    ));
    assert!(launch_mode(None, false, true).is_err());
    assert!(launch_mode(Some("owner"), true, true).is_err());
    assert!(launch_mode(None, true, true).is_err());
}

fn run(
    id: String,
    preview: bool,
    mode: runtime::Launch<'_>,
    mirror: bool,
    sink: &StreamSink<Progress>,
    cancel: &AtomicBool,
    target: runtime::Destination<'_>,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let meter = Mutex::new(Meter { last: None });
    let launched = AtomicBool::new(false);
    let result = runtime::run(
        &root,
        &id,
        mode,
        mirror,
        cancel,
        &|phase, verified, total, bytes, remaining| {
            let pid = if let Phase::Running(pid) = phase {
                launched.store(true, Ordering::Release);
                pid
            } else {
                0
            };
            let stage = match phase {
                Phase::Metadata => Stage::Metadata,
                Phase::Java => Stage::Java,
                Phase::Libraries => Stage::Libraries,
                Phase::Assets => Stage::Assets,
                Phase::Authorizing => Stage::Authorizing,
                Phase::Starting => {
                    *PREPARING.lock().unwrap() = None;
                    Stage::Starting
                }
                Phase::Running(_) => Stage::Running,
            };
            let Some(speed) =
                meter
                    .lock()
                    .unwrap()
                    .sample(phase, bytes, verified == total || bytes == 0)
            else {
                return;
            };
            if sink
                .add(Progress {
                    stage,
                    verified: verified as u32,
                    total: total as u32,
                    remaining: remaining as i64,
                    speed,
                    pid,
                })
                .is_err()
            {
                cancel.store(true, Ordering::Release);
            }
        },
        target,
    );
    // Index newly created saves even after a crash. An indexing failure must
    // never replace the process result or make a successful game look failed.
    if launched.load(Ordering::Acquire) {
        if let Ok(row) = runtime::instance(&root, &id) {
            if !row.archived && matches!(migration::development(&root, &row), Ok(None)) {
                let _ = world_index::refresh(&root, &[row]);
            }
        }
    }
    if cancel.load(Ordering::Acquire) {
        Ok(())
    } else {
        result
    }
}

struct Meter {
    last: Option<(Phase, std::time::Instant, u64)>,
}
impl Meter {
    fn sample(&mut self, phase: Phase, bytes: u64, finished: bool) -> Option<i64> {
        let now = std::time::Instant::now();
        let mut speed = 0;
        if let Some((previous, then, start)) = self.last {
            if previous == phase && bytes >= start {
                let elapsed = now.duration_since(then);
                if !finished && elapsed.as_millis() < 200 {
                    return None;
                }
                if elapsed.as_millis() >= 100 {
                    speed = ((bytes - start) as f64 / elapsed.as_secs_f64()) as i64;
                }
            }
        }
        self.last = Some((phase, now, bytes));
        Some(speed)
    }
}

fn game(preview: bool, id: &str) -> Result<PathBuf, String> {
    let root = data(preview)?;
    runtime::instance(&root, id)?;
    runtime::game_dir(&root, id)
}
pub struct DependencyIssue {
    pub line: u32,
    pub parent: String,
    pub target: String,
    pub mod_id: String,
    pub constraint: String,
    pub installed: Option<String>,
    pub enabled: Option<String>,
    pub repair: Option<String>,
}

pub struct World {
    pub folder: String,
    pub name: String,
    pub icon: Option<String>,
    pub modified: i64,
    pub mode: Option<i32>,
    pub difficulty: Option<i32>,
    pub played: Option<i64>,
    pub backup: bool,
}

fn world_game(root: &Path, id: &str) -> Result<PathBuf, String> {
    let row = runtime::instance(root, id)?;
    if migration::development(root, &row)?.is_some() {
        return Err("Select an active library instance".into());
    }
    runtime::game_dir(root, id)
}

pub fn list_worlds(id: String, preview: bool) -> Result<Vec<World>, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    Ok(dimensions_core::worlds::list(&world_game(&root, &id)?)?
        .into_iter()
        .map(|w| World {
            folder: w.folder,
            name: w.name,
            icon: w.icon,
            modified: w.modified,
            mode: w.mode,
            difficulty: w.difficulty,
            played: w.played,
            backup: w.backup,
        })
        .collect())
}

pub fn copy_world(
    id: String,
    preview: bool,
    folder: String,
    target: String,
    action: String,
) -> Result<String, String> {
    if (action == "copy") == (target == id) {
        return Err("Invalid world destination".into());
    }
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _source = runtime::instance_lock(&root, &id)?;
    let _destination = if target != id {
        Some(runtime::instance_lock(&root, &target)?)
    } else {
        None
    };
    let source = world_game(&root, &id)?;
    let destination = world_game(&root, &target)?;
    dimensions_core::worlds::copy(&source, &folder, &destination, &action)
}

pub struct SessionReport {
    pub text: String,
    pub culprit: i32,
    pub issues: Vec<DependencyIssue>,
    pub advice: String,
    pub diagnostic_code: Option<String>,
}

pub fn session_log(preview: bool, id: String) -> Result<SessionReport, String> {
    let _stable = storage(&data(preview)?, false)?;
    let folder = game(preview, &id)?;
    let runtime::LogReport {
        text,
        line,
        advice,
        diagnostic_code,
    } = if folder
        .join("launcher.log")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        runtime::log_report(&folder)?
    } else {
        runtime::LogReport::default()
    };
    use dimensions_core::requirements;
    let parsed = requirements::parse(&text);
    let current = mods::enabled_versions(&folder, &parsed);
    let blocked: std::collections::HashSet<_> = parsed
        .iter()
        .filter(|r| !requirements::can_install(r))
        .map(|r| r.id.clone())
        .collect();
    let mut repair_keys = modrinth::RepairKeys::new(&text);
    let issues = parsed
        .into_iter()
        .map(|r| {
            let enabled = current
                .as_ref()
                .ok()
                .and_then(|versions| versions.get(&r.id))
                .cloned();
            let repair = (current.is_ok() && enabled == r.installed && !blocked.contains(&r.id))
                .then(|| repair_keys.key(&r.id));
            DependencyIssue {
                enabled,
                line: r.line as u32,
                parent: r.parent,
                target: r.target,
                mod_id: r.id,
                constraint: r.constraint,
                installed: r.installed,
                repair,
            }
        })
        .collect();
    Ok(SessionReport {
        issues,
        culprit: line.map_or(-1, |line| line as i32),
        advice: advice.unwrap_or_default().to_owned(),
        diagnostic_code: diagnostic_code.map(str::to_owned),
        text,
    })
}
pub fn list_screenshots(preview: bool, id: String) -> Result<Vec<String>, String> {
    let _stable = storage(&data(preview)?, false)?;
    let dir = game(preview, &id)?.join("screenshots");
    if !dir.try_exists().map_err(|e| e.to_string())? {
        return Ok(vec![]);
    }
    if !dir.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("Invalid screenshots directory".into());
    }
    let mut images = Vec::new();
    for entry in fs::read_dir(dir).map_err(|e| e.to_string())? {
        let path = entry.map_err(|e| e.to_string())?.path();
        let Some(name) = path.to_str() else { continue };
        if !path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
            matches!(
                e.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "webp"
            )
        }) {
            continue;
        }
        let Ok(meta) = path.symlink_metadata() else {
            continue;
        };
        if meta.is_file() {
            images.push((meta.modified().ok(), name.to_owned()));
        }
    }
    images.sort_unstable_by(|a, b| b.cmp(a));
    Ok(images.into_iter().map(|(_, path)| path).collect())
}
pub fn open_folder(preview: bool, id: String, screenshots: bool) -> Result<(), String> {
    let _stable = storage(&data(preview)?, false)?;
    let mut folder = game(preview, &id)?;
    if screenshots {
        folder.push("screenshots");
        fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    }
    open::that(folder).map_err(|e| e.to_string())
}
pub fn mirror_enabled(preview: bool) -> Result<bool, String> {
    network::mirror(&data(preview)?)
}
pub fn set_mirror(preview: bool, enabled: bool) -> Result<(), String> {
    network::set_mirror(&data(preview)?, enabled)
}

pub struct ModIssue {
    pub id: String,
    pub constraint: String,
    pub installed: Option<String>,
    pub disabled: Option<String>,
}

pub struct GameMod {
    pub filename: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
    pub issues: Vec<ModIssue>,
}
fn mod_game(
    preview: bool,
    id: &str,
) -> Result<(PathBuf, String, mods::Target, library::Loader), String> {
    let root = data(preview)?;
    let row = runtime::instance(&root, id)?;
    let target = mods::Target::for_instance(&row)?;
    Ok((
        runtime::game_dir(&root, id)?,
        row.version,
        target,
        row.loader,
    ))
}
pub fn list_mods(id: String, preview: bool) -> Result<Vec<GameMod>, String> {
    let _stable = storage(&data(preview)?, false)?;
    let (folder, version, target, loader) = mod_game(preview, &id)?;
    Ok(mods::list(
        &folder,
        target,
        &version,
        loader.version().unwrap_or_default(),
    )?
    .into_iter()
    .map(|m| GameMod {
        filename: m.filename,
        name: m.name,
        version: m.version,
        enabled: m.enabled,
        issues: m
            .issues
            .into_iter()
            .map(|issue| ModIssue {
                id: issue.id,
                constraint: issue.constraint,
                installed: issue.installed,
                disabled: issue.disabled,
            })
            .collect(),
    })
    .collect())
}
pub fn import_mod(id: String, preview: bool, path: String) -> Result<(), String> {
    let _stable = storage(&data(preview)?, false)?;
    let _lock = runtime::instance_lock(&data(preview)?, &id)?;
    let (folder, _, target, _) = mod_game(preview, &id)?;
    mods::import(&folder, Path::new(&path), target)
}
pub fn can_undo_mod(id: String, preview: bool) -> Result<bool, String> {
    let _stable = storage(&data(preview)?, false)?;
    let (folder, _, target, _) = mod_game(preview, &id)?;
    Ok(target == mods::Target::Fabric && modrinth::can_undo(&folder))
}

pub fn undo_mod(id: String, preview: bool) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _lock = runtime::instance_lock(&root, &id)?;
    let (folder, _, target, _) = mod_game(preview, &id)?;
    if target != mods::Target::Fabric {
        return Err("No Fabric replacement to undo".into());
    }
    modrinth::undo(&folder)
}

pub fn toggle_mod(id: String, preview: bool, filename: String) -> Result<(), String> {
    let _stable = storage(&data(preview)?, false)?;
    let _lock = runtime::instance_lock(&data(preview)?, &id)?;
    let (folder, _, target, _) = mod_game(preview, &id)?;
    mods::toggle(&folder, &filename, target)
}
pub fn enable_dependency(
    id: String,
    preview: bool,
    dependency: String,
    filename: String,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _lock = runtime::instance_lock(&root, &id)?;
    let (folder, version, target, loader) = mod_game(preview, &id)?;
    if target != mods::Target::Fabric {
        return Err("Select a Fabric instance".into());
    }
    mods::enable_dependency(
        &folder,
        &version,
        &dependency,
        &filename,
        loader.version().unwrap_or_default(),
    )
}

pub struct Project {
    pub id: String,
    pub title: String,
    pub description: String,
}
pub struct RequiredMod {
    pub parent: String,
    pub child: String,
}
pub struct ModRelease {
    pub filename: String,
    pub version: String,
}
pub struct ModPlan {
    pub replacing: Option<String>,
    pub releases: Vec<ModRelease>,
    pub edges: Vec<RequiredMod>,
    pub files: Vec<String>,
    pub digest: String,
}
pub fn search_mods(id: String, preview: bool, query: String) -> Result<Vec<Project>, String> {
    let root = data(preview)?;
    let row = runtime::instance(&root, &id)?;
    Ok(network::with_settings(&root, || {
        modrinth::search(&query, &row.version, mods::Target::for_instance(&row)?)
    })?
    .into_iter()
    .map(|p| Project {
        id: p.id,
        title: p.title,
        description: p.description,
    })
    .collect())
}
pub fn plan_mod(
    id: String,
    preview: bool,
    project: String,
    repair: Option<String>,
) -> Result<ModPlan, String> {
    let _stable = storage(&data(preview)?, false)?;
    let (folder, mc, target, _) = mod_game(preview, &id)?;
    network::with_settings(&data(preview)?, || {
        modrinth::plan(&folder, &project, &mc, repair.as_deref(), target)
    })
    .map(mod_plan)
}

pub fn plan_mod_batch(id: String, preview: bool, projects: Vec<String>) -> Result<ModPlan, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let (folder, mc, target, _) = mod_game(preview, &id)?;
    network::with_settings(&root, || {
        modrinth::plan_batch(&folder, &projects, &mc, target)
    })
    .map(mod_plan)
}

pub fn install_mod_batch(
    id: String,
    preview: bool,
    projects: Vec<String>,
    digest: String,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _lock = runtime::instance_lock(&root, &id)?;
    let (folder, mc, target, _) = mod_game(preview, &id)?;
    network::with_settings(&root, || {
        modrinth::install_batch(&folder, &projects, &mc, &digest, target)
    })
}

fn mod_plan(plan: modrinth::Plan) -> ModPlan {
    ModPlan {
        replacing: plan.replacing,
        releases: plan
            .releases
            .into_iter()
            .map(|(filename, version)| ModRelease { filename, version })
            .collect(),
        edges: plan
            .edges
            .into_iter()
            .map(|(parent, child)| RequiredMod { parent, child })
            .collect(),
        files: plan.files,
        digest: plan.digest,
    }
}
pub fn install_mod(
    id: String,
    preview: bool,
    project: String,
    digest: String,
    repair: Option<String>,
) -> Result<(), String> {
    let _stable = storage(&data(preview)?, false)?;
    let _lock = runtime::instance_lock(&data(preview)?, &id)?;
    let (folder, mc, target, _) = mod_game(preview, &id)?;
    network::with_settings(&data(preview)?, || {
        modrinth::install(&folder, &project, &mc, &digest, repair.as_deref(), target)
    })
}

pub struct LocalPack {
    pub name: String,
    pub enabled: bool,
    pub valid: bool,
    pub folder: bool,
    pub bytes: i64,
}

pub fn list_packs(id: String, preview: bool, shaders: bool) -> Result<Vec<LocalPack>, String> {
    let _stable = storage(&data(preview)?, false)?;
    assets::list(&game(preview, &id)?, shaders).map(local_packs)
}

fn local_packs(packs: Vec<assets::Pack>) -> Vec<LocalPack> {
    packs
        .into_iter()
        .map(|p| LocalPack {
            name: p.name,
            valid: p.valid,
            enabled: p.enabled,
            folder: p.folder,
            bytes: p.bytes as i64,
        })
        .collect()
}

pub fn list_datapacks(preview: bool, id: String, folder: String) -> Result<Vec<LocalPack>, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    worlds::list_datapacks(&world_game(&root, &id)?, &folder).map(local_packs)
}

pub fn import_datapack(
    preview: bool,
    id: String,
    folder: String,
    path: String,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _lock = runtime::instance_lock(&root, &id)?;
    worlds::import_datapack(&world_game(&root, &id)?, &folder, Path::new(&path))
}

pub fn toggle_datapack(
    preview: bool,
    id: String,
    folder: String,
    name: String,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _lock = runtime::instance_lock(&root, &id)?;
    worlds::toggle_datapack(&world_game(&root, &id)?, &folder, &name)
}

pub fn import_pack(id: String, preview: bool, shaders: bool, path: String) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _lock = runtime::instance_lock(&root, &id)?;
    dimensions_core::assets::import(&runtime::game_dir(&root, &id)?, shaders, Path::new(&path))
}

pub fn toggle_pack(id: String, preview: bool, shaders: bool, name: String) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _lock = runtime::instance_lock(&root, &id)?;
    dimensions_core::assets::toggle(&runtime::game_dir(&root, &id)?, shaders, &name)
}

pub fn open_packs(id: String, preview: bool, shaders: bool) -> Result<(), String> {
    let _stable = storage(&data(preview)?, false)?;
    let dir = dimensions_core::assets::folder(&game(preview, &id)?, shaders)?;
    open::that(dir).map_err(|e| e.to_string())
}

pub struct PackProject {
    pub project_url: Option<String>,
    pub author_url: Option<String>,
    pub icon_url: Option<String>,
    pub id: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
}
pub struct PackRelease {
    pub release_type: String,
    pub id: String,
    pub name: String,
    pub number: String,
    pub games: Vec<String>,
    pub loaders: Vec<String>,
}
fn projects(rows: Vec<pack::PackProject>) -> Vec<PackProject> {
    rows.into_iter()
        .map(|v| PackProject {
            project_url: v.project_url,
            author_url: v.author_url,
            icon_url: v.icon_url,
            id: v.id,
            title: v.title,
            description: v.description,
            author: v.author,
            downloads: v.downloads,
        })
        .collect()
}
fn releases(rows: Vec<pack::PackRelease>) -> Vec<PackRelease> {
    rows.into_iter()
        .map(|v| PackRelease {
            release_type: v.release_type,
            id: v.id,
            name: v.name,
            number: v.number,
            games: v.games,
            loaders: v.loaders,
        })
        .collect()
}
pub struct PackTag {
    pub id: String,
    pub name: String,
}

pub struct PackLink {
    pub label: String,
    pub url: String,
}
pub struct PackDetails {
    pub body: String,
    pub links: Vec<PackLink>,
}
pub fn modpack_details(
    preview: bool,
    curseforge: bool,
    project: String,
) -> Result<PackDetails, String> {
    let details = network::with_settings(&data(preview)?, || {
        if curseforge {
            curseforge::modpack_details(&project)
        } else {
            pack::modpack_details(&project)
        }
    })?;
    Ok(PackDetails {
        body: details.body,
        links: details
            .links
            .into_iter()
            .map(|(label, url)| PackLink { label, url })
            .collect(),
    })
}
pub struct PackFilterOptions {
    pub categories: Vec<PackTag>,
    pub loaders: Vec<PackTag>,
    pub versions: Vec<PackTag>,
    pub release_types: Vec<PackTag>,
    pub major_versions: Vec<String>,
    pub open_source: bool,
}
pub fn modpack_filters(preview: bool, curseforge: bool) -> Result<PackFilterOptions, String> {
    let options = network::with_settings(&data(preview)?, || {
        if curseforge {
            curseforge::modpack_filters()
        } else {
            pack::modpack_filters()
        }
    })?;
    let tags = |rows: Vec<pack::PackTag>| {
        rows.into_iter()
            .map(|v| PackTag {
                id: v.id,
                name: v.name,
            })
            .collect()
    };
    Ok(PackFilterOptions {
        categories: tags(options.categories),
        loaders: tags(options.loaders),
        versions: tags(options.versions),
        major_versions: options.major_versions,
        open_source: !curseforge,
        release_types: ["Release", "Beta", "Alpha"]
            .into_iter()
            .map(|name| PackTag {
                id: name.to_ascii_lowercase(),
                name: name.into(),
            })
            .collect(),
    })
}

#[expect(
    clippy::too_many_arguments,
    reason = "FRB exposes individual search filters as Dart named arguments"
)]
pub fn search_modpacks(
    preview: bool,
    curseforge: bool,
    query: String,
    offset: u32,
    sort: String,
    tags: Vec<String>,
    loaders: Vec<String>,
    versions: Vec<String>,
    release_types: Vec<String>,
    open_source: bool,
) -> Result<Vec<PackProject>, String> {
    // Both platforms expose release channels on versions, not search hits.
    if release_types
        .iter()
        .any(|t| !matches!(t.as_str(), "release" | "beta" | "alpha"))
    {
        return Err("Invalid release type".into());
    }
    let filters = pack::Filters {
        tags: &tags,
        loaders: &loaders,
        versions: &versions,
        open_source,
    };
    network::with_settings(&data(preview)?, || {
        if curseforge {
            curseforge::search_modpacks(&query, offset, &sort, filters)
        } else {
            pack::search_modpacks(&query, offset, &sort, filters)
        }
    })
    .map(projects)
}
pub fn pack_releases(project: String, preview: Option<bool>) -> Result<Vec<PackRelease>, String> {
    network::with_settings(&data(preview.unwrap_or_default())?, || {
        pack::releases(&project)
    })
    .map(releases)
}

pub fn search_content(
    preview: bool,
    id: String,
    kind: String,
    query: String,
    offset: u32,
) -> Result<Vec<PackProject>, String> {
    let root = data(preview)?;
    let row = runtime::instance(&root, &id)?;
    network::with_settings(&root, || {
        pack::search_content(&kind, &query, &row.version, offset)
    })
    .map(projects)
}

pub fn content_releases(
    preview: bool,
    id: String,
    kind: String,
    project: String,
) -> Result<Vec<PackRelease>, String> {
    let root = data(preview)?;
    let row = runtime::instance(&root, &id)?;
    network::with_settings(&root, || {
        pack::content_releases(&kind, &project, &row.version)
    })
    .map(releases)
}

pub fn install_content(
    preview: bool,
    id: String,
    kind: String,
    project: String,
    version: String,
    folder: Option<String>,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _lock = runtime::instance_lock(&root, &id)?;
    let row = runtime::instance(&root, &id)?;
    let game = world_game(&root, &id)?;
    let fetch = || {
        network::with_settings(&root, || {
            pack::fetch_content(
                &root.join("runtime"),
                &kind,
                &project,
                &version,
                &row.version,
            )
        })
    };
    match (kind.as_str(), folder.as_deref()) {
        ("datapack", Some(world)) => worlds::download_datapack(&game, world, fetch),
        ("resourcepack" | "shader", None) => assets::import(&game, kind == "shader", &fetch()?),
        _ => Err("Select a world for data packs only".into()),
    }
}
pub fn curseforge_configured() -> bool {
    curseforge::configured()
}
pub fn search_curseforge(
    kind: String,
    query: String,
    offset: u32,
    preview: Option<bool>,
) -> Result<Vec<PackProject>, String> {
    network::with_settings(&data(preview.unwrap_or_default())?, || {
        curseforge::search(&kind, &query, offset)
    })
    .map(projects)
}
pub fn curseforge_releases(
    kind: String,
    project: String,
    preview: Option<bool>,
) -> Result<Vec<PackRelease>, String> {
    network::with_settings(&data(preview.unwrap_or_default())?, || {
        curseforge::releases(&kind, &project)
    })
    .map(releases)
}
pub fn fetch_curseforge(
    preview: bool,
    kind: String,
    project: String,
    version: String,
) -> Result<String, String> {
    let root = data(preview)?;
    network::with_settings(&root, || {
        curseforge::fetch(&root.join("runtime"), &kind, &project, &version)
    })?
    .into_os_string()
    .into_string()
    .map_err(|_| "Invalid content path".into())
}
pub fn fetch_pack(preview: bool, project: String, version: String) -> Result<String, String> {
    let root = data(preview)?;
    network::with_settings(&root, || {
        pack::fetch(&root.join("runtime"), &project, &version)
    })?
    .into_os_string()
    .into_string()
    .map_err(|_| "Invalid pack path".into())
}
pub struct PackReview {
    pub name: String,
    pub version: String,
    pub loader: String,
    pub required_files: Vec<String>,
    pub optional: Vec<String>,
    pub overrides: Vec<String>,
    pub digest: String,
}
pub struct PackEvent {
    pub file: Option<String>,
    pub file_done: u32,
    pub file_total: u32,
    pub done: u32,
    pub total: u32,
    pub instance: Option<Instance>,
}
static PACK_CANCEL: AtomicBool = AtomicBool::new(false);
static PACK: Mutex<()> = Mutex::new(());
pub fn inspect_pack(path: String) -> Result<PackReview, String> {
    let value = pack::inspect(Path::new(&path))?;
    Ok(PackReview {
        name: value.name,
        version: value.version,
        loader: match value.loader.version() {
            Some(v) => format!("{} {v}", value.loader.name()),
            None => value.loader.name().into(),
        },
        required_files: value.required,
        optional: value.optional,
        overrides: value.overrides,
        digest: value.digest,
    })
}
pub fn cancel_pack() {
    PACK_CANCEL.store(true, Ordering::Release);
}
#[expect(
    clippy::too_many_arguments,
    reason = "FRB exposes optional install layout fields as Dart named arguments"
)]
pub fn install_pack(
    preview: bool,
    path: String,
    digest: String,
    name: String,
    selected: Vec<String>,
    icon: Option<String>,
    group: Option<String>,
    sink: StreamSink<PackEvent>,
) {
    let Ok(_guard) = PACK.try_lock() else {
        let _ = sink.add_error("Already importing a pack".to_string());
        return;
    };
    PACK_CANCEL.store(false, Ordering::Release);
    if sink
        .add(PackEvent {
            done: 0,
            total: 0,
            file: None,
            file_done: 0,
            file_total: 0,
            instance: None,
        })
        .is_err()
    {
        return;
    }
    let result = data(preview).and_then(|root| {
        let _stable = storage(&root, false)?;
        network::with_settings(&root, || {
            pack::install_with_layout(
                &root,
                Path::new(&path),
                &digest,
                name,
                selected,
                &PACK_CANCEL,
                &|progress| {
                    if sink
                        .add(PackEvent {
                            file: progress.file.map(str::to_owned),
                            file_done: progress.file_done,
                            file_total: progress.file_total,
                            done: progress.done as u32,
                            total: progress.total as u32,
                            instance: None,
                        })
                        .is_err()
                    {
                        cancel_pack();
                    }
                },
                icon,
                group,
            )
        })
        .map(|row| instance(&root, row))
    });
    match result {
        Ok(row) => {
            let _ = sink.add(PackEvent {
                file: None,
                file_done: 0,
                file_total: 0,
                done: 1,
                total: 1,
                instance: Some(row),
            });
        }
        Err(e) if PACK_CANCEL.load(Ordering::Acquire) && e == "Import cancelled" => (),
        Err(e) => {
            let _ = sink.add_error(e);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn samples_do_not_carry_bytes_across_phases_or_retries() {
        let mut meter = Meter {
            last: Some((
                Phase::Assets,
                std::time::Instant::now() - std::time::Duration::from_secs(1),
                1000,
            )),
        };
        let speed = meter.sample(Phase::Assets, 2000, false).unwrap();
        assert!(speed > 0 && speed <= 1000);
        assert_eq!(meter.sample(Phase::Libraries, 50, false), Some(0));
        assert_eq!(meter.sample(Phase::Libraries, 0, true), Some(0));
    }
    // Exercise the same platform directory lookup as the generated bridge. A child
    // process keeps HOME and XDG_DATA_HOME out of unrelated parallel tests.
    #[cfg(unix)]
    #[test]
    fn preview_and_release_do_not_share_network_settings_or_runtime_files() {
        const CHILD: &str = "DIMENSIONS_TEST_NETWORK_ROOT";
        let Some(home) = std::env::var_os(CHILD) else {
            let temp = tempfile::tempdir().unwrap();
            let path = temp.path().canonicalize().unwrap();
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", std::thread::current().name().unwrap()])
                .env(CHILD, &path)
                .env("HOME", &path)
                .env("XDG_DATA_HOME", &path)
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "{}",
                String::from_utf8_lossy(&result.stdout)
            );
            return;
        };
        let root = data(false).unwrap();
        let preview = data(true).unwrap();
        assert!(root.starts_with(&home) && preview.starts_with(&home));
        assert_ne!(root, preview);
        save_download_settings(
            false,
            DownloadSettings {
                proxy: "direct".into(),
                offline: false,
            },
        )
        .unwrap();
        save_download_settings(
            true,
            DownloadSettings {
                proxy: "http://127.0.0.1:31337".into(),
                offline: true,
            },
        )
        .unwrap();
        assert!(!download_settings(false).unwrap().offline);
        assert!(download_settings(true).unwrap().offline);
        assert_eq!(download_settings(false).unwrap().proxy, "direct");
        assert_eq!(
            download_settings(true).unwrap().proxy,
            "http://127.0.0.1:31337"
        );
        assert_eq!(download_cache_bytes(true).unwrap(), 0);
        let versions = preview.join("runtime/versions");
        fs::create_dir_all(&versions).unwrap();
        let catalog = r#"{"versions":[{"id":"26.3","type":"release","sha1":"8a56e718e635b6285e362744be29149f3402cc6c","url":"https://piston-meta.mojang.com/v1/packages/8a56e718e635b6285e362744be29149f3402cc6c/26.3.json"}]}"#;
        fs::write(versions.join("version_manifest_v2.json"), catalog).unwrap();
        let local = game_versions(true, true).unwrap();
        assert_eq!(local.len(), 1);
        assert_eq!(local[0].id, "26.3");
        assert_eq!(download_cache_bytes(true).unwrap(), catalog.len() as u64);
        assert_eq!(download_cache_bytes(false).unwrap(), 0);
        fs::create_dir_all(root.join("runtime")).unwrap();
        fs::write(root.join("runtime/release-only"), b"separate").unwrap();
        assert_eq!(download_cache_bytes(false).unwrap(), 8);
        assert_eq!(download_cache_bytes(true).unwrap(), catalog.len() as u64);
        assert!(save_download_settings(
            true,
            DownloadSettings {
                proxy: "http://user@example.org".into(),
                offline: false
            }
        )
        .is_err());
        assert!(download_settings(true).unwrap().offline);
        assert!(!download_settings(false).unwrap().offline);
    }

    #[test]
    fn aggregate_does_not_create_files_or_show_archived_or_development_sources() {
        let tmp = tempfile::tempdir().unwrap();
        let root = &tmp.path().join("new");
        let empty = read_library(root).unwrap();
        assert!(empty.instances.is_empty() && empty.worlds.is_empty() && empty.servers.is_empty());
        assert!(!root.exists());
        let dir = root.join("instances");
        let add = |name: &str| {
            library::create(&dir, name.into(), "26.3".into(), library::Loader::Vanilla).unwrap()
        };
        let base = add("Main");
        let archived = add("Archive");
        let dev = migration::develop(root, &base.id, 2, 2048, None).unwrap();
        for row in [&base, &archived, &dev[0]] {
            let save = root.join("games").join(&row.id).join("saves/World");
            fs::create_dir_all(&save).unwrap();
            fs::write(save.join("level.dat"), b"invalid").unwrap();
        }
        library::batch_archive(&dir, &[archived.id], true).unwrap();
        let result = read_library(root).unwrap();
        assert_eq!(result.instances.len(), 1);
        assert_eq!(result.instances[0].id, base.id);
        assert_eq!(result.worlds.len(), 1);
        assert_eq!(result.worlds[0].instance_id, base.id);
        assert!(!root.join("world-index.json").exists());
        assert!(!root.join("server-book.json").exists());
        assert!(!root.join("storage.lock").exists());
    }

    #[test]
    fn batch_archive_locks_duplicate_ids_once() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("instances");
        let row =
            library::create(&dir, "Main".into(), "26.3".into(), library::Loader::Vanilla).unwrap();
        archive_instances(root, &[row.id.clone(), row.id], true).unwrap();
        assert!(library::list(&dir).unwrap()[0].archived);
    }

    #[test]
    fn damaged_player_does_not_hide_other_instances_or_become_a_regular_game() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let base = library::create(
            &root.join("instances"),
            "Main".into(),
            "26.3".into(),
            library::Loader::Vanilla,
        )
        .unwrap();
        let players = migration::develop(root, &base.id, 2, 2048, None).unwrap();
        fs::write(
            root.join("development")
                .join(format!("{}.json", players[0].id)),
            b"{",
        )
        .unwrap();
        let normal = instances_by_kind(root, false).unwrap();
        let dev = instances_by_kind(root, true).unwrap();
        assert_eq!(normal.len(), 1);
        assert_eq!(normal[0].id, base.id);
        assert_eq!(dev.len(), 1);
        assert_eq!(dev[0].id, players[1].id);
        assert!(migration::discard(root, &players[0].id).is_err());
    }

    #[test]
    fn relocation_excludes_publishers_without_serializing_clients() {
        let tmp = tempfile::tempdir().unwrap();
        let a = storage(tmp.path(), false).unwrap();
        let b = storage(tmp.path(), false).unwrap();
        assert!(storage(tmp.path(), true).is_err());
        drop((a, b));
        let _moving = storage(tmp.path(), true).unwrap();
        assert!(storage(tmp.path(), false).is_err());
    }
}
