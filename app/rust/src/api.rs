use crate::frb_generated::StreamSink;
use dimensions_core::{
    accounts, library, modrinth, mods, pack,
    runtime::{self, Phase},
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

pub struct Instance {
    pub id: String,
    pub name: String,
    pub version: String,
    pub fabric: bool,
    pub archived: bool,
    pub pinned: bool,
    pub memory_mb: u32,
    pub last_played: i64,
    pub cover_path: Option<String>,
}
fn instance(root: &Path, value: library::Instance) -> Instance {
    let cover = root.join("covers").join(&value.id);
    Instance {
        id: value.id,
        name: value.name,
        version: value.version,
        fabric: value.fabric,
        archived: value.archived,
        pinned: value.pinned,
        memory_mb: value.memory_mb,
        last_played: value.last_played as i64,
        cover_path: cover
            .is_file()
            .then(|| cover.to_string_lossy().into_owned()),
    }
}
pub fn list_instances(preview: bool) -> Result<Vec<Instance>, String> {
    let root = data(preview)?;
    Ok(library::list(&root.join("instances"))?
        .into_iter()
        .map(|v| instance(&root, v))
        .collect())
}
pub fn create_instance(
    name: String,
    version: String,
    fabric: bool,
    preview: bool,
) -> Result<Instance, String> {
    let root = data(preview)?;
    library::create(&root.join("instances"), name, version, fabric).map(|v| instance(&root, v))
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
}
fn profiles(list: accounts::Accounts) -> Vec<Profile> {
    list.profiles
        .into_iter()
        .map(|p| Profile {
            selected: list.selected.as_ref() == Some(&p.id),
            name: p.name,
            id: p.id,
        })
        .collect()
}
pub fn accounts_list(preview: bool) -> Result<Vec<Profile>, String> {
    accounts::list(&data(preview)?).map(profiles)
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
}
static PREPARING: Mutex<Option<(String, std::sync::Arc<AtomicBool>)>> = Mutex::new(None);

pub fn panorama(version: String, preview: bool) -> Result<Vec<String>, String> {
    dimensions_core::panorama::extract(&data(preview)?, &version)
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

pub fn launch(
    id: String,
    preview: bool,
    account: Option<String>,
    mirror: bool,
    sink: StreamSink<Progress>,
) {
    if let Err(error) = run(id, preview, account, mirror, &sink) {
        let _ = sink.add_error(error);
    }
}
fn run(
    id: String,
    preview: bool,
    account: Option<String>,
    mirror: bool,
    sink: &StreamSink<Progress>,
) -> Result<(), String> {
    let root = data(preview)?;
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    {
        let mut state = PREPARING.lock().unwrap();
        if state.is_some() {
            return Err("A game or installation is already active".into());
        }
        *state = Some((id.clone(), cancel.clone()));
    }
    let result = runtime::run(
        &root,
        &id,
        account.as_deref(),
        mirror,
        &cancel,
        &|phase, verified, total| {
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
                Phase::Running => Stage::Running,
            };
            if total > 200 && verified != total && !verified.is_multiple_of(20) {
                return;
            }
            if sink
                .add(Progress {
                    stage,
                    verified: verified as u32,
                    total: total as u32,
                })
                .is_err()
            {
                cancel.store(true, Ordering::Release);
            }
        },
    );
    let mut state = PREPARING.lock().unwrap();
    if state
        .as_ref()
        .is_some_and(|(_, flag)| std::sync::Arc::ptr_eq(flag, &cancel))
    {
        *state = None;
    }
    if cancel.load(Ordering::Acquire) {
        Ok(())
    } else {
        result
    }
}

fn game(preview: bool, id: &str) -> Result<PathBuf, String> {
    let root = data(preview)?;
    runtime::instance(&root, id)?;
    runtime::game_dir(&root, id)
}
pub fn session_log(preview: bool, id: String) -> Result<String, String> {
    let folder = game(preview, &id)?;
    if !folder.join("launcher.log").exists() {
        return Ok(String::new());
    }
    runtime::log_tail(&folder)
}
pub fn open_folder(preview: bool, id: String, screenshots: bool) -> Result<(), String> {
    let mut folder = game(preview, &id)?;
    if screenshots {
        folder.push("screenshots");
        fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    }
    open::that(folder).map_err(|e| e.to_string())
}
pub fn mirror_enabled(preview: bool) -> Result<bool, String> {
    Ok(data(preview)?.join("bmclapi").exists())
}
pub fn set_mirror(preview: bool, enabled: bool) -> Result<(), String> {
    let root = data(preview)?;
    fs::create_dir_all(&root).map_err(|e| e.to_string())?;
    let path = root.join("bmclapi");
    if enabled {
        if !path.exists() {
            fs::File::create_new(path).map_err(|e| e.to_string())?;
        }
    } else if path.exists() {
        fs::remove_file(path).map_err(|e| e.to_string())?;
    }
    Ok(())
}

pub struct GameMod {
    pub filename: String,
    pub name: String,
    pub version: String,
    pub enabled: bool,
}
fn fabric_game(preview: bool, id: &str) -> Result<(PathBuf, String), String> {
    let root = data(preview)?;
    let row = runtime::instance(&root, id)?;
    if !row.fabric {
        return Err("This instance uses Vanilla".into());
    }
    Ok((runtime::game_dir(&root, id)?, row.version))
}
pub fn list_mods(id: String, preview: bool) -> Result<Vec<GameMod>, String> {
    Ok(mods::list(&fabric_game(preview, &id)?.0)?
        .into_iter()
        .map(|m| GameMod {
            filename: m.filename,
            name: m.name,
            version: m.version,
            enabled: m.enabled,
        })
        .collect())
}
pub fn import_mod(id: String, preview: bool, path: String) -> Result<(), String> {
    let _lock = runtime::instance_lock(&data(preview)?, &id)?;
    mods::import(&fabric_game(preview, &id)?.0, Path::new(&path))
}
pub fn toggle_mod(id: String, preview: bool, filename: String) -> Result<(), String> {
    let _lock = runtime::instance_lock(&data(preview)?, &id)?;
    mods::toggle(&fabric_game(preview, &id)?.0, &filename)
}
pub struct Project {
    pub id: String,
    pub title: String,
    pub description: String,
}
pub struct ModPlan {
    pub files: Vec<String>,
    pub digest: String,
}
pub fn search_mods(id: String, preview: bool, query: String) -> Result<Vec<Project>, String> {
    Ok(modrinth::search(&query, &fabric_game(preview, &id)?.1)?
        .into_iter()
        .map(|p| Project {
            id: p.id,
            title: p.title,
            description: p.description,
        })
        .collect())
}
pub fn plan_mod(id: String, preview: bool, project: String) -> Result<ModPlan, String> {
    let (folder, mc) = fabric_game(preview, &id)?;
    let plan = modrinth::plan(&folder, &project, &mc)?;
    Ok(ModPlan {
        files: plan.files,
        digest: plan.digest,
    })
}
pub fn install_mod(
    id: String,
    preview: bool,
    project: String,
    digest: String,
) -> Result<(), String> {
    let _lock = runtime::instance_lock(&data(preview)?, &id)?;
    let (folder, mc) = fabric_game(preview, &id)?;
    modrinth::install(&folder, &project, &mc, &digest)
}

pub struct PackReview {
    pub name: String,
    pub version: String,
    pub fabric: bool,
    pub required_files: Vec<String>,
    pub optional: Vec<String>,
    pub overrides: Vec<String>,
    pub digest: String,
}
pub struct PackEvent {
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
        fabric: value.fabric,
        required_files: value.required,
        optional: value.optional,
        overrides: value.overrides,
        digest: value.digest,
    })
}
pub fn cancel_pack() {
    PACK_CANCEL.store(true, Ordering::Release);
}
pub fn install_pack(
    preview: bool,
    path: String,
    digest: String,
    name: String,
    selected: Vec<String>,
    sink: StreamSink<PackEvent>,
) {
    let Ok(_guard) = PACK.try_lock() else {
        let _ = sink.add_error("Already importing a pack".to_string());
        return;
    };
    PACK_CANCEL.store(false, Ordering::Release);
    let result = data(preview).and_then(|root| {
        pack::install(
            &root,
            Path::new(&path),
            &digest,
            name,
            selected,
            &PACK_CANCEL,
            &|done, total| {
                if sink
                    .add(PackEvent {
                        done: done as u32,
                        total: total as u32,
                        instance: None,
                    })
                    .is_err()
                {
                    cancel_pack();
                }
            },
        )
        .map(|row| instance(&root, row))
    });
    match result {
        Ok(row) => {
            let _ = sink.add(PackEvent {
                done: 1,
                total: 1,
                instance: Some(row),
            });
        }
        Err(e) if !PACK_CANCEL.load(Ordering::Acquire) => {
            let _ = sink.add_error(e);
        }
        Err(_) => (),
    }
}
