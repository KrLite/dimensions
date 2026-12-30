use crate::frb_generated::StreamSink;
use dimensions_core::{
    accounts, assets, continue_target as home, curseforge, library, migration, mod_queue, modrinth,
    mods, network, operation, pack, preferences, removal, run_config,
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

use dimensions_core::preferences::storage;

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
    pub accent: String,
    pub custom_hue: u16,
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
    Ok(settings_view(&root, preferences::load(&root)?))
}

fn settings_view(root: &Path, value: preferences::Preferences) -> AppSettings {
    AppSettings {
        accent: value.accent,
        custom_hue: value.custom_hue,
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
    }
}

#[derive(Default)]
pub struct AppSettingsPatch {
    pub accent: Option<String>,
    pub custom_hue: Option<u16>,
    pub app_icon: Option<String>,
    pub dark_app_icon: Option<String>,
    pub use_dark_app_icon: Option<bool>,
    pub language: Option<String>,
    pub appearance: Option<String>,
    pub motion: Option<String>,
    pub memory_mb: Option<u32>,
    pub java_runtimes: Option<Vec<JavaRuntimeSetting>>,
}

pub fn settings_patch(preview: bool, patch: AppSettingsPatch) -> Result<AppSettings, String> {
    let root = data(preview)?;
    let value = preferences::patch(
        &root,
        preferences::Patch {
            accent: patch.accent,
            custom_hue: patch.custom_hue,
            app_icon: patch.app_icon,
            dark_app_icon: patch.dark_app_icon,
            use_dark_app_icon: patch.use_dark_app_icon,
            language: patch.language,
            appearance: patch.appearance,
            motion: patch.motion,
            memory_mb: patch.memory_mb,
            java_runtimes: patch
                .java_runtimes
                .unwrap_or_default()
                .into_iter()
                .map(|v| preferences::JavaRuntimeSetting {
                    major: v.major,
                    path: v.path,
                })
                .collect(),
        },
    )?;
    Ok(settings_view(&root, value))
}

pub fn relocate_games(
    preview: bool,
    expected_source: String,
    destination: String,
) -> Result<AppSettings, String> {
    let root = data(preview)?;
    let value = preferences::relocate(&root, &expected_source, destination)?;
    Ok(settings_view(&root, value))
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
    pub source_id: Option<String>,
    pub source_name: Option<String>,
    pub game_navigation: Option<bool>,
}
fn instance(root: &Path, value: library::Instance) -> Instance {
    let cover = root.join("covers").join(&value.id);
    let source = value.origin();
    let game_navigation =
        runtime::game_navigation_compatible(&value).then_some(value.game_navigation);
    Instance {
        source_id: source.map(|origin| origin.source_id.clone()),
        source_name: source.map(|origin| origin.source_name.clone()),
        id: value.id,
        name: value.name,
        version: value.version,
        loader: value.loader.name().into(),
        loader_version: value.loader.version().map(String::from),
        archived: value.archived,
        pinned: value.pinned,
        memory_mb: value.memory_mb,
        last_played: value.last_played as i64,
        game_navigation,
        cover_path: cover
            .is_file()
            .then(|| cover.to_string_lossy().into_owned()),
    }
}
pub struct BranchWorld {
    pub trial: bool,
    pub id: String,
    pub name: String,
    pub folder: String,
    pub bytes: u64,
}
pub struct BranchReview {
    pub operation_id: String,
    pub confirmation: String,
    pub source_name: String,
    pub version: String,
    pub loader: String,
    pub bytes: u64,
    pub worlds: Vec<BranchWorld>,
}
fn branch_loader(loader: &library::Loader) -> String {
    match loader.version() {
        Some(v) => format!("{} {v}", loader.name()),
        None => loader.name().to_owned(),
    }
}

pub fn branch_review(preview: bool, source_id: String) -> Result<BranchReview, String> {
    let review = library::branch::review(&data(preview)?, &source_id)?;
    let loader = branch_loader(&review.loader);
    Ok(BranchReview {
        operation_id: review.operation_id,
        confirmation: review.confirmation,
        source_name: review.source_name,
        version: review.version,
        loader,
        bytes: review.bytes,
        worlds: review
            .worlds
            .into_iter()
            .map(|world| BranchWorld {
                trial: world.trial,
                id: world.id,
                name: world.name,
                folder: world.folder,
                bytes: world.bytes,
            })
            .collect(),
    })
}
pub fn branch_source(preview: bool, id: String) -> Result<Option<Instance>, String> {
    let root = data(preview)?;
    Ok(library::branch::source_of(&root, &id)?.map(|row| instance(&root, row)))
}
pub struct BranchOrigin {
    pub id: String,
    pub created_name: String,
    pub current_name: Option<String>,
    pub archived: bool,
}
pub struct BranchMember {
    pub id: String,
    pub name: String,
    pub archived: bool,
}
pub struct BranchFamily {
    pub origin: Option<BranchOrigin>,
    pub siblings: Vec<BranchMember>,
    pub children: Vec<BranchMember>,
}
pub fn branch_family(preview: bool, id: String) -> Result<BranchFamily, String> {
    use library::branch::family;
    let family = family::family(&data(preview)?, &id)?;
    let member = |row: family::Member| BranchMember {
        id: row.id,
        name: row.name,
        archived: row.archived,
    };
    Ok(BranchFamily {
        origin: family.origin.map(|source| BranchOrigin {
            id: source.id,
            created_name: source.created_name,
            current_name: source.current_name,
            archived: source.archived,
        }),
        siblings: family.siblings.into_iter().map(member).collect(),
        children: family.children.into_iter().map(member).collect(),
    })
}

pub enum BranchChangeKind {
    Added,
    Removed,
    Changed,
    Enabled,
    Disabled,
}
pub struct BranchChange {
    pub path: String,
    pub kind: BranchChangeKind,
    pub before_enabled: Option<bool>,
    pub after_enabled: Option<bool>,
}
pub struct BranchComparison {
    pub version_before: String,
    pub version_now: String,
    pub loader_before: String,
    pub loader_now: String,
    pub pending: bool,
    pub mods: Vec<BranchChange>,
    pub configs: Vec<BranchChange>,
}
pub fn branch_comparison(preview: bool, id: String) -> Result<BranchComparison, String> {
    use library::branch::diff::{self, Kind};
    let result = diff::compare(&data(preview)?, &id)?;
    let change = |entry: diff::Change| BranchChange {
        path: entry.path,
        before_enabled: entry.before_enabled,
        after_enabled: entry.after_enabled,
        kind: match entry.kind {
            Kind::Added => BranchChangeKind::Added,
            Kind::Removed => BranchChangeKind::Removed,
            Kind::Changed => BranchChangeKind::Changed,
            Kind::Enabled => BranchChangeKind::Enabled,
            Kind::Disabled => BranchChangeKind::Disabled,
        },
    };
    Ok(BranchComparison {
        version_before: result.version_before,
        version_now: result.version_now,
        loader_before: branch_loader(&result.loader_before),
        loader_now: branch_loader(&result.loader_now),
        pending: result.pending,
        mods: result.mods.into_iter().map(change).collect(),
        configs: result.configs.into_iter().map(change).collect(),
    })
}

pub fn recover_branches(preview: bool) -> Result<(), String> {
    library::branch::recover(&data(preview)?)
}

pub struct BranchEvent {
    pub cancel_id: String,
    pub instance: Option<Instance>,
    pub failure: Option<OperationFailure>,
}

pub fn create_branch(
    preview: bool,
    source_id: String,
    operation_id: String,
    confirmation: String,
    name: String,
    world_ids: Vec<String>,
    sink: StreamSink<BranchEvent>,
) -> Result<(), String> {
    let root = data(preview)?;
    // Each invocation has its own cancellation scope, including a retry of the same durable intent.
    std::thread::Builder::new()
        .name("Branch creation".into())
        .spawn(move || {
            let job = operation::Operation::begin(&root, "branch");
            let cancel_id = job.id().to_owned();
            if sink
                .add(BranchEvent {
                    cancel_id: cancel_id.clone(),
                    instance: None,
                    failure: None,
                })
                .is_err()
            {
                return;
            }
            let result = job.run(|| {
                library::branch::create(
                    &root,
                    library::branch::Request {
                        source_id,
                        operation_id,
                        confirmation,
                        name,
                        world_ids,
                    },
                )
            });
            let event = match result {
                Ok(row) => BranchEvent {
                    cancel_id,
                    instance: Some(instance(&root, row)),
                    failure: None,
                },
                Err(message) => BranchEvent {
                    cancel_id,
                    instance: None,
                    failure: Some(operation_failure(job.failure(message))),
                },
            };
            drop(job);
            let _ = sink.add(event);
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

fn operation_failure(error: operation::Failure) -> OperationFailure {
    OperationFailure {
        category: error.category.into(),
        stage: error.stage.into(),
        file: error.file,
        message: error.message,
    }
}

pub struct TrackedSession {
    pub id: String,
    pub attempt: Option<String>,
}

pub enum SessionOwnership {
    Owned,
    Unconfirmed,
    Ended,
}
pub enum SessionSettlement {
    Pending,
    Settled,
}

pub struct SessionProbe {
    pub id: String,
    pub attempt: Option<String>,
    pub pid: Option<u32>,
    pub started: Option<i64>,
    pub demo: Option<bool>,
    pub ownership: SessionOwnership,
    pub settlement: SessionSettlement,
    pub error: Option<String>,
}

pub fn session_probes(
    preview: bool,
    tracked: Vec<TrackedSession>,
) -> Result<Vec<SessionProbe>, String> {
    probe_sessions(&data(preview)?, tracked)
}

fn probe_sessions(root: &Path, tracked: Vec<TrackedSession>) -> Result<Vec<SessionProbe>, String> {
    if tracked.is_empty() && !root.try_exists().map_err(|e| e.to_string())? {
        return Ok(Vec::new());
    }
    let _stable = storage(root, false)?;
    let mut probes = runtime::session_probes(root)?;
    for item in tracked {
        if probes
            .iter()
            .any(|p| p.id == item.id && (item.attempt.is_none() || p.attempt == item.attempt))
        {
            continue;
        }
        let state = match item.attempt.as_deref() {
            Some(attempt) => runtime::probe_attempt(root, &item.id, attempt)?,
            None => runtime::probe_unregistered(root, &item.id)?,
        };
        probes.push(state);
    }
    Ok(probes
        .into_iter()
        .map(|p| SessionProbe {
            id: p.id,
            attempt: p.attempt,
            pid: p.pid,
            started: p.started,
            demo: p.demo,
            error: p.error,
            ownership: match p.ownership {
                runtime::SessionOwnership::Owned => SessionOwnership::Owned,
                runtime::SessionOwnership::Unconfirmed => SessionOwnership::Unconfirmed,
                runtime::SessionOwnership::Ended => SessionOwnership::Ended,
            },
            settlement: match p.settlement {
                runtime::SessionSettlement::Pending => SessionSettlement::Pending,
                runtime::SessionSettlement::Settled => SessionSettlement::Settled,
            },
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
    rows.retain(|row| !row.archived && matches!(migration::legacy_player(root, row), Ok(false)));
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
    pub menu_only: Option<bool>,
    pub trial: Option<String>,
    pub instance_id: String,
    pub world_id: String,
    pub folder: String,
    pub direct: bool,
    pub requires_copy: bool,
}

fn world_target(w: world_index::WorldTarget) -> WorldTarget {
    WorldTarget {
        menu_only: Some(w.menu_only),
        trial: w.trial,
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
    trial: String,
) -> Result<WorldTarget, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    world_index::copy_to(&root, &id, &instance_id, &trial).map(world_target)
}

#[derive(PartialEq)]
pub struct ContinueTarget {
    pub world_name: Option<String>,
    pub server_name: Option<String>,
    pub instance_id: String,
    pub account_id: Option<String>,
    pub world_id: Option<String>,
    pub server_id: Option<String>,
    pub address: Option<String>,
    pub configured_instance_id: Option<String>,
    pub configured_account_id: Option<String>,
}

fn continue_view(target: home::ContinueTarget) -> ContinueTarget {
    let mut result = ContinueTarget {
        world_name: None,
        server_name: None,
        instance_id: target.instance_id,
        account_id: target.account_id,
        world_id: None,
        server_id: None,
        address: None,
        configured_instance_id: None,
        configured_account_id: None,
    };
    match target.destination {
        home::Destination::Instance => (),
        home::Destination::World { world_id } => {
            result.world_name = target.name;
            result.world_id = Some(world_id);
        }
        home::Destination::Server {
            server_id,
            address,
            configured_instance_id,
            configured_account_id,
        } => {
            result.server_name = target.name;
            result.server_id = Some(server_id);
            result.address = Some(address);
            result.configured_instance_id = configured_instance_id;
            result.configured_account_id = configured_account_id;
        }
    }
    result
}

pub fn continue_target(preview: bool) -> Result<Option<ContinueTarget>, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    Ok(home::select(&root)?.map(continue_view))
}

pub fn revalidate_continue(
    preview: bool,
    target: ContinueTarget,
) -> Result<ContinueTarget, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let (destination, name) = match (target.world_id, target.server_id, target.address) {
        (Some(world_id), None, None) => (home::Destination::World { world_id }, target.world_name),
        (None, Some(server_id), Some(address)) => (
            home::Destination::Server {
                server_id,
                address,
                configured_instance_id: target.configured_instance_id,
                configured_account_id: target.configured_account_id,
            },
            target.server_name,
        ),
        (None, None, None) => (home::Destination::Instance, None),
        _ => return Err("Invalid continue target".into()),
    };
    home::revalidate(
        &root,
        &home::ContinueTarget {
            instance_id: target.instance_id,
            account_id: target.account_id,
            destination,
            name,
        },
    )
    .map(continue_view)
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
    ordinary_instances(&data(preview)?)
}

fn ordinary_instances(root: &Path) -> Result<Vec<Instance>, String> {
    let _stable = storage(root, false)?;
    Ok(library::list(&root.join("instances"))?
        .into_iter()
        .filter(|row| matches!(migration::legacy_player(root, row), Ok(false)))
        .map(|row| instance(root, row))
        .collect())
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

pub struct EnvironmentBackup {
    pub backup_id: String,
    pub version: String,
    pub loader: String,
    pub confirmation: String,
    pub file_count: u32,
    pub total_bytes: u64,
}
pub struct ConfigConflict {
    pub id: String,
    pub path: String,
    pub current: Option<String>,
    pub session: String,
}
pub struct EnvironmentReview {
    pub backups: Vec<EnvironmentBackup>,
    pub conflicts: Vec<ConfigConflict>,
    pub retained: Vec<String>,
}
pub fn environment_review(preview: bool, id: String) -> Result<EnvironmentReview, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let backups = library::version_backups(&root, &id)?
        .into_iter()
        .map(|v| EnvironmentBackup {
            backup_id: v.backup_id,
            version: v.version,
            loader: match v.loader.version() {
                Some(n) => format!("{} {n}", v.loader.name()),
                None => v.loader.name().into(),
            },
            confirmation: v.confirmation,
            file_count: v.file_count as u32,
            total_bytes: v.total_bytes,
        })
        .collect();
    let _guard = runtime::instance_lock(&root, &id)?;
    let game = runtime::game_dir(&root, &id)?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let conflicts = run_config::conflicts(&game)?
        .into_iter()
        .map(|c| ConfigConflict {
            id: c.id,
            path: c.path,
            current: c.current.map(|p| p.display().to_string()),
            session: c.session.display().to_string(),
        })
        .collect();
    Ok(EnvironmentReview {
        backups,
        conflicts,
        retained: runtime::retained_files(&game)?,
    })
}
pub fn open_recovery(preview: bool, id: String) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _guard = runtime::instance_lock(&root, &id)?;
    let game = runtime::game_dir(&root, &id)?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    open::that(runtime::recovery_directory(&game)?).map_err(|e| e.to_string())
}
pub fn resolve_config(
    preview: bool,
    id: String,
    conflict_id: String,
    accept_session: bool,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let _guard = runtime::instance_lock(&root, &id)?;
    let game = runtime::game_dir(&root, &id)?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    run_config::resolve(&game, &conflict_id, accept_session)
}
pub fn restore_environment(
    preview: bool,
    id: String,
    backup_id: String,
    confirmation: String,
    name: String,
) -> Result<Instance, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let backup = library::version_backups(&root, &id)?
        .into_iter()
        .find(|v| v.backup_id == backup_id && v.confirmation == confirmation)
        .ok_or("The backup changed. Review it again.")?;
    network::with_settings(&root, || {
        library::restore_version_backup(&root, &backup, name, &confirmation)
    })
    .map(|row| instance(&root, row))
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
            matches!(migration::legacy_player(&root, &row), Ok(false)).then_some(InstanceLayout {
                id: row.id,
                icon: row.icon,
                group: row.group,
                template: row.template,
            })
        })
        .collect())
}

pub fn instance_groups(preview: bool) -> Result<Vec<String>, String> {
    library::groups(&data(preview)?.join("instances"))
}

pub fn edit_instance_group(
    preview: bool,
    previous: Option<String>,
    name: Option<String>,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    library::edit_group(&root.join("instances"), previous, name)
}

pub fn group_instances(preview: bool, ids: Vec<String>, group: String) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    library::organize(&root, &ids, &group)
}

pub fn set_instance_game_navigation(
    preview: bool,
    id: String,
    enabled: bool,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    library::set_game_navigation(&root, &id, enabled, runtime::game_navigation_compatible)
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
    MissingFiles,
}
pub struct Progress {
    pub attempt: Option<String>,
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
    repair: bool,
    mirror: bool,
    server: Option<String>,
    world_id: Option<String>,
    navigation: Option<String>,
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
    let navigation = match navigation.map(|value| parse_navigation(&value)).transpose() {
        Ok(value) => value,
        Err(error) => {
            *state = None;
            let _ = sink.add_error(error);
            return;
        }
    };
    let sink = std::sync::Arc::new(sink);
    let errors = sink.clone();
    let result = std::thread::Builder::new()
        .name("Minecraft session".into())
        .spawn(move || {
            let result = launch_mode(account.as_deref(), demo, offline).and_then(|mode| {
                operation::with_cancellation(cancel.clone(), || {
                    run(
                        id,
                        preview,
                        mode,
                        runtime::InstallOptions {
                            mirror,
                            repair,
                            navigation,
                        },
                        &sink,
                        &cancel,
                        runtime::Destination {
                            server: server.as_deref(),
                            world_id: world_id.as_deref(),
                        },
                    )
                })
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
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct NavigationRequest {
    attempt: String,
    nonce: String,
    port: u16,
}

fn parse_navigation(value: &str) -> Result<runtime::Navigation, String> {
    let request: NavigationRequest =
        serde_json::from_str(value).map_err(|_| "Invalid navigation request".to_owned())?;
    if request.port == 0
        || uuid::Uuid::try_parse(&request.attempt).is_err()
        || uuid::Uuid::try_parse(&request.nonce).is_err()
    {
        return Err("Invalid navigation request".into());
    }
    let executable = std::env::current_exe().map_err(|_| "Navigation resources unavailable")?;
    let resources = navigation_resources(&executable)?;
    Ok(runtime::Navigation {
        attempt: request.attempt,
        nonce: request.nonce,
        port: request.port,
        resources,
    })
}

fn navigation_resources(executable: &Path) -> Result<PathBuf, String> {
    executable
        .parent()
        .and_then(Path::parent)
        .map(|contents| contents.join("Resources/DimensionsNavigation"))
        .ok_or_else(|| "Navigation resources unavailable".into())
}

#[test]
fn navigation_request_is_strict_and_uses_bundle_resources() {
    let request = parse_navigation(
        r#"{"attempt":"018f47f2-68ab-7d8c-90ef-0123456789ab","nonce":"018f47f2-68ab-7d8c-90ef-abcdef012345","port":32123}"#,
    )
    .unwrap();
    assert_eq!(request.port, 32123);
    assert_eq!(
        navigation_resources(Path::new(
            "/Applications/Dimensions.app/Contents/MacOS/Dimensions"
        ))
        .unwrap(),
        PathBuf::from("/Applications/Dimensions.app/Contents/Resources/DimensionsNavigation")
    );
    for invalid in [
        "{}",
        r#"{"attempt":"bad","nonce":"018f47f2-68ab-7d8c-90ef-abcdef012345","port":32123}"#,
        r#"{"attempt":"018f47f2-68ab-7d8c-90ef-0123456789ab","nonce":"018f47f2-68ab-7d8c-90ef-abcdef012345","port":0}"#,
        r#"{"attempt":"018f47f2-68ab-7d8c-90ef-0123456789ab","nonce":"018f47f2-68ab-7d8c-90ef-abcdef012345","port":32123,"extra":true}"#,
    ] {
        assert!(parse_navigation(invalid).is_err(), "{invalid}");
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
    options: runtime::InstallOptions,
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
        options,
        cancel,
        &|phase, verified, total, bytes, remaining| {
            let Some(speed) =
                meter
                    .lock()
                    .unwrap()
                    .sample(phase.clone(), bytes, verified == total || bytes == 0)
            else {
                return;
            };
            let mut pid = 0;
            let mut attempt = None;
            let stage = match phase {
                Phase::Metadata => Stage::Metadata,
                Phase::MissingFiles => Stage::MissingFiles,
                Phase::Java => Stage::Java,
                Phase::Libraries => Stage::Libraries,
                Phase::Assets => Stage::Assets,
                Phase::Authorizing => Stage::Authorizing,
                Phase::Starting => {
                    *PREPARING.lock().unwrap() = None;
                    Stage::Starting
                }
                Phase::Running(child, identity) => {
                    launched.store(true, Ordering::Release);
                    pid = child;
                    attempt = Some(identity);
                    Stage::Running
                }
            };
            if sink
                .add(Progress {
                    attempt,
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
            if !row.archived && matches!(migration::legacy_player(&root, &row), Ok(false)) {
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
        if let Some((previous, then, start)) = self.last.take() {
            if previous == phase && bytes >= start {
                let elapsed = now.duration_since(then);
                if !finished && elapsed.as_millis() < 200 {
                    self.last = Some((previous, then, start));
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
    runtime::instance(root, id)?;
    runtime::game_dir(root, id)
}

pub fn list_worlds(id: String, preview: bool) -> Result<Vec<World>, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let game = world_game(&root, &id)?;
    runtime::ensure_worlds_settled(&game)?;
    Ok(dimensions_core::worlds::list(&game)?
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
    session_report(preview, &id, false)
}

pub fn complete_session_log(preview: bool, id: String) -> Result<SessionReport, String> {
    session_report(preview, &id, true)
}

fn session_report(preview: bool, id: &str, complete: bool) -> Result<SessionReport, String> {
    let _stable = storage(&data(preview)?, false)?;
    let folder = game(preview, id)?;
    let (mut prefix, report) = if folder
        .join("launcher.log")
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        if complete {
            runtime::complete_log_report(&folder)?
        } else {
            (String::new(), runtime::log_report(&folder)?)
        }
    } else {
        (String::new(), runtime::LogReport::default())
    };
    let runtime::LogReport {
        text,
        line,
        advice,
        diagnostic_code,
    } = report;
    let preceding = prefix.bytes().filter(|b| *b == b'\n').count();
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
                line: (preceding + r.line) as u32,
                parent: r.parent,
                target: r.target,
                mod_id: r.id,
                constraint: r.constraint,
                installed: r.installed,
                repair,
            }
        })
        .collect();
    let text = if prefix.is_empty() {
        text
    } else {
        prefix.push_str(&text);
        prefix.truncate(prefix.trim_end_matches(['\r', '\n']).len());
        prefix
    };
    Ok(SessionReport {
        issues,
        culprit: line.map_or(-1, |line| (preceding + line) as i32),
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
pub struct ModChanges {
    pub attempt: Option<String>,
    pub can_stage: bool,
    pub fingerprint: Option<String>,
    pub changes: Vec<String>,
    pub conflicts: Vec<String>,
}

pub fn mod_changes(preview: bool, id: String) -> Result<ModChanges, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let game = runtime::game_dir(&root, &id)?;
    let attempt = runtime::mod_attempt(&root, &id)?;
    let can_stage = attempt.is_some();
    let Some(plan) = mod_queue::preview(&game)? else {
        return Ok(ModChanges {
            can_stage,
            attempt,
            fingerprint: None,
            changes: vec![],
            conflicts: vec![],
        });
    };
    let label = |change: mod_queue::Change| {
        format!(
            "{} {}",
            match change.kind {
                mod_queue::ChangeKind::Added => "+",
                mod_queue::ChangeKind::Removed => "−",
                mod_queue::ChangeKind::Modified => "~",
            },
            change.name
        )
    };
    Ok(ModChanges {
        can_stage,
        attempt,
        fingerprint: Some(plan.fingerprint),
        changes: plan.changes.into_iter().map(label).collect(),
        conflicts: plan.conflicts.into_iter().map(label).collect(),
    })
}

pub fn resolve_mod_changes(
    preview: bool,
    id: String,
    fingerprint: String,
    keep: bool,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    runtime::resolve_mod_plan(
        &root,
        &id,
        &fingerprint,
        if keep {
            mod_queue::Resolution::KeepPending
        } else {
            mod_queue::Resolution::Discard
        },
    )
}

pub fn list_mods(id: String, preview: bool) -> Result<Vec<GameMod>, String> {
    let _stable = storage(&data(preview)?, false)?;
    let (folder, version, target, loader) = mod_game(preview, &id)?;
    Ok(mod_queue::read(&folder, |game| {
        mods::list(game, target, &version, loader.version().unwrap_or_default())
    })?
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
pub fn import_mod(
    id: String,
    preview: bool,
    path: String,
    attempt: Option<String>,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    runtime::import_mod(&root, &id, attempt.as_deref(), Path::new(&path))
}
pub fn can_undo_mod(id: String, preview: bool) -> Result<bool, String> {
    let _stable = storage(&data(preview)?, false)?;
    let (folder, _, target, _) = mod_game(preview, &id)?;
    mod_queue::read(&folder, |game| {
        Ok(target == mods::Target::Fabric && modrinth::can_undo(game))
    })
}

pub fn undo_mod(id: String, preview: bool) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let (_, _, target, _) = mod_game(preview, &id)?;
    if target != mods::Target::Fabric {
        return Err("No Fabric replacement to undo".into());
    }
    runtime::edit_mods(&root, &id, modrinth::undo)
}

pub fn toggle_mod(id: String, preview: bool, filename: String) -> Result<(), String> {
    let _stable = storage(&data(preview)?, false)?;
    let (_, _, target, _) = mod_game(preview, &id)?;
    runtime::edit_mods(&data(preview)?, &id, |game| {
        mods::toggle(game, &filename, target)
    })
}
pub fn enable_dependency(
    id: String,
    preview: bool,
    dependency: String,
    filename: String,
) -> Result<(), String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let (_, version, target, loader) = mod_game(preview, &id)?;
    if target != mods::Target::Fabric {
        return Err("Select a Fabric instance".into());
    }
    runtime::edit_mods(&root, &id, |game| {
        mods::enable_dependency(
            game,
            &version,
            &dependency,
            &filename,
            loader.version().unwrap_or_default(),
        )
    })
}

pub struct Project {
    pub icon_url: Option<String>,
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
        icon_url: p.icon_url,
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
        mod_queue::read(&folder, |game| {
            modrinth::plan(game, &project, &mc, repair.as_deref(), target)
        })
    })
    .map(mod_plan)
}

pub fn plan_mod_batch(id: String, preview: bool, projects: Vec<String>) -> Result<ModPlan, String> {
    let root = data(preview)?;
    let _stable = storage(&root, false)?;
    let (folder, mc, target, _) = mod_game(preview, &id)?;
    network::with_settings(&root, || {
        mod_queue::read(&folder, |game| {
            modrinth::plan_batch(game, &projects, &mc, target)
        })
    })
    .map(mod_plan)
}

pub fn install_mod_batch(
    id: String,
    preview: bool,
    projects: Vec<String>,
    digest: String,
    sink: StreamSink<PackEvent>,
) {
    transfer(preview, "mod", sink, move |root, _, _| {
        let _stable = storage(root, false)?;
        let (_, mc, target, _) = mod_game(preview, &id)?;
        runtime::edit_mods(root, &id, |game| {
            modrinth::install_batch(game, &projects, &mc, &digest, target)
        })?;
        Ok(PackEvent::default())
    });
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
    sink: StreamSink<PackEvent>,
) {
    transfer(preview, "mod", sink, move |root, _, _| {
        let _stable = storage(root, false)?;
        let (_, mc, target, _) = mod_game(preview, &id)?;
        runtime::edit_mods(root, &id, |game| {
            modrinth::install(game, &project, &mc, &digest, repair.as_deref(), target)
        })?;
        Ok(PackEvent::default())
    });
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
pub struct PackPage {
    pub projects: Vec<PackProject>,
    pub next_offset: Option<u32>,
}
fn page(value: pack::PackPage) -> PackPage {
    PackPage {
        projects: projects(value.projects),
        next_offset: value.next_offset,
    }
}

pub fn fetch_media(preview: bool, url: String, kind: String) -> Result<String, String> {
    dimensions_core::media::fetch(&data(preview)?, &url, &kind)?
        .into_os_string()
        .into_string()
        .map_err(|_| "Invalid media path".into())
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
) -> Result<PackPage, String> {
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
            curseforge::search_modpacks_page(&query, offset, &sort, filters)
        } else {
            pack::search_modpacks_page(&query, offset, &sort, filters)
        }
    })
    .map(page)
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
) -> Result<PackPage, String> {
    let root = data(preview)?;
    let row = runtime::instance(&root, &id)?;
    network::with_settings(&root, || {
        pack::search_content_page(&kind, &query, &row.version, offset)
    })
    .map(page)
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
) -> Result<PackPage, String> {
    network::with_settings(&data(preview.unwrap_or_default())?, || {
        curseforge::search_page(&kind, &query, offset)
    })
    .map(page)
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
    sink: StreamSink<PackEvent>,
) {
    transfer(preview, "archive", sink, move |root, _, _| {
        let file = curseforge::fetch(&root.join("runtime"), &kind, &project, &version)?;
        archive_result(file)
    });
}
pub fn fetch_pack(preview: bool, project: String, version: String, sink: StreamSink<PackEvent>) {
    transfer(preview, "archive", sink, move |root, _, _| {
        let file = pack::fetch(&root.join("runtime"), &project, &version)?;
        archive_result(file)
    });
}
fn archive_result(file: PathBuf) -> Result<PackEvent, String> {
    let archive = file
        .into_os_string()
        .into_string()
        .map_err(|_| "Invalid archive path")?;
    Ok(PackEvent {
        archive: Some(archive),
        ..Default::default()
    })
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
pub struct OperationFailure {
    pub category: String,
    pub stage: String,
    pub file: Option<String>,
    pub message: String,
}
#[derive(Default)]
pub struct PackEvent {
    pub operation_id: Option<String>,
    pub failure: Option<OperationFailure>,
    pub archive: Option<String>,
    pub published: Option<bool>,
    pub file: Option<String>,
    pub file_done: u32,
    pub file_total: u32,
    pub done: u32,
    pub total: u32,
    pub instance: Option<Instance>,
}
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
pub fn cancel_operation(preview: bool, operation_id: String) -> Result<bool, String> {
    Ok(operation::cancel(&data(preview)?, &operation_id))
}

fn transfer(
    preview: bool,
    stage: &'static str,
    sink: StreamSink<PackEvent>,
    work: impl FnOnce(&Path, &operation::Operation, &StreamSink<PackEvent>) -> Result<PackEvent, String>
        + Send
        + 'static,
) {
    // Leave bridge workers available for cancellation while a body read blocks.
    let sink = std::sync::Arc::new(sink);
    let errors = sink.clone();
    if let Err(e) = std::thread::Builder::new()
        .name("Content transfer".into())
        .spawn(move || {
            let root = match data(preview) {
                Ok(path) => path,
                Err(e) => {
                    let _ = sink.add_error(e);
                    return;
                }
            };
            let job = operation::Operation::begin(&root, stage);
            if sink
                .add(PackEvent {
                    operation_id: Some(job.id().into()),
                    ..Default::default()
                })
                .is_err()
            {
                return;
            }
            let result = job.run(|| {
                network::with_settings(&root, || {
                    operation::checkpoint()?;
                    work(&root, &job, &sink)
                })
            });
            let mut event = match result {
                Ok(mut event) => {
                    event.published = Some(true);
                    event.done = 1;
                    event.total = 1;
                    event
                }
                Err(error) => {
                    let error = job.failure(error);
                    PackEvent {
                        failure: Some(operation_failure(error)),
                        ..Default::default()
                    }
                }
            };
            event.operation_id = Some(job.id().into());
            drop(job);
            let _ = sink.add(event);
        })
    {
        let _ = errors.add_error(e.to_string());
    }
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
    transfer(preview, "pack", sink, move |root, job, sink| {
        let _guard = PACK.try_lock().map_err(|_| "Already importing a pack")?;
        let _stable = storage(root, false)?;
        let row = pack::install_with_layout(
            root,
            Path::new(&path),
            &digest,
            name,
            selected,
            job.flag(),
            &|progress| {
                if sink
                    .add(PackEvent {
                        operation_id: Some(job.id().into()),
                        file: progress.file.map(str::to_owned),
                        file_done: progress.file_done,
                        file_total: progress.file_total,
                        done: progress.done as u32,
                        total: progress.total as u32,
                        ..Default::default()
                    })
                    .is_err()
                {
                    operation::cancel(root, job.id());
                }
            },
            icon,
            group,
        )?;
        Ok(PackEvent {
            instance: Some(instance(root, row)),
            ..Default::default()
        })
    });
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
        let target = preview.with_file_name("Chosen");
        let old = settings_get(true).unwrap();
        let changed =
            relocate_games(true, old.games.clone(), target.display().to_string()).unwrap();
        assert_eq!(changed.games, target.display().to_string());
        let patched = settings_patch(
            true,
            AppSettingsPatch {
                appearance: Some("dark".into()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(patched.games, changed.games);
        assert!(relocate_games(true, old.games, String::new()).is_err());
        assert!(settings_get(false).unwrap().games.is_empty());
        assert_eq!(settings_get(false).unwrap().appearance, "system");
        assert_eq!(settings_get(true).unwrap().appearance, "dark");
        assert!(target.is_dir());
        assert!(!preview.join("games").exists());
        let saved = preferences::load(&preview).unwrap();
        assert!(saved.java_runtimes.is_empty());
        assert!(!patched.java_runtimes.is_empty());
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
    fn aggregate_does_not_create_files_or_show_archived_or_legacy_sources() {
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
        let legacy = add("Legacy");
        fs::create_dir(root.join("development")).unwrap();
        fs::write(
            root.join("development").join(format!("{}.json", legacy.id)),
            b"legacy",
        )
        .unwrap();
        for row in [&base, &archived, &legacy] {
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
    fn damaged_legacy_marker_never_grants_normal_access_or_changes_user_files() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let dir = root.join("instances");
        let old = library::create(
            &dir,
            "Legacy".into(),
            "26.3".into(),
            library::Loader::Vanilla,
        )
        .unwrap();
        let main =
            library::create(&dir, "Home".into(), "26.3".into(), library::Loader::Vanilla).unwrap();
        let game = runtime::game_dir(root, &old.id).unwrap();
        let file = game.join("player.save");
        fs::write(&file, b"retained").unwrap();
        let marker = root.join("development").join(format!("{}.json", old.id));
        fs::create_dir(marker.parent().unwrap()).unwrap();
        fs::write(&marker, b"{broken").unwrap();
        let record = dir.join(format!("{}.json", old.id));
        let before = fs::read(&record).unwrap();
        assert!(migration::duplicate(root, &old.id, "Copy".into()).is_err());
        assert!(library::update(&dir, &old.id, "Pin".into(), 2048, false, true).is_err());
        assert!(archive_instances(root, std::slice::from_ref(&old.id), false).is_err());
        assert!(runtime::instance(root, &old.id).is_err());
        let normal = ordinary_instances(root).unwrap();
        assert_eq!(normal.len(), 1);
        assert_eq!(normal[0].id, main.id);
        assert_eq!(fs::read(marker).unwrap(), b"{broken");
        assert_eq!(fs::read(record).unwrap(), before);
        assert_eq!(fs::read(file).unwrap(), b"retained");
        assert_eq!(fs::read_dir(game).unwrap().count(), 1);
        assert_eq!(fs::read_dir(root.join("games")).unwrap().count(), 1);
    }

    #[test]
    fn recovery_does_not_create_game_paths_or_invent_unavailable_process_identity() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("unused");
        assert!(probe_sessions(&root, Vec::new()).unwrap().is_empty());
        assert!(!root.exists());
        let row = library::create(
            &root.join("instances"),
            "A".into(),
            "26.3".into(),
            library::Loader::Vanilla,
        )
        .unwrap();
        let lock = runtime::instance_lock(&root, &row.id).unwrap();
        let mut unknown = probe_sessions(&root, Vec::new()).unwrap();
        assert_eq!(unknown.len(), 1);
        let blocked = unknown.remove(0);
        assert_eq!(blocked.id, row.id);
        assert!(matches!(blocked.ownership, SessionOwnership::Unconfirmed));
        assert!(
            blocked.pid.is_none()
                && blocked.attempt.is_none()
                && blocked.started.is_none()
                && blocked.demo.is_none()
        );
        drop(lock);
        for _ in 0..2 {
            let ended = probe_sessions(
                &root,
                vec![TrackedSession {
                    id: row.id.clone(),
                    attempt: None,
                }],
            )
            .unwrap();
            assert_eq!(ended.len(), 1);
            assert!(matches!(ended[0].ownership, SessionOwnership::Ended));
            assert!(matches!(ended[0].settlement, SessionSettlement::Settled));
        }
    }
}
