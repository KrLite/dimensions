//! An ordinary game with a creation-time baseline. Only the instance JSON
//! makes a branch visible; neither origin nor baseline is used at launch.
use super::{Instance, Loader};
use crate::{
    migration::{self, branch_inputs as inputs},
    mod_queue, operation, preferences, run_config, runtime, swap, world_trust,
    worlds::{self, branch as saves},
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    path::{Path, PathBuf},
};
use uuid::Uuid;

pub mod diff;
pub mod family;

#[cfg(test)]
mod tests;

const VERSION: u8 = 1;
const STORE: &str = "branches";
const CHANGED: &str = "The source changed. Review the branch again.";
const INVALID: &str = "Cannot verify the branch transaction";
const MISMATCH: &str = "This operation was already used for a different branch";
const REMOVED: &str = "The branch is no longer available";
const MAX: u64 = 96 * 1024 * 1024;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub(super) enum Link {
    Current(Origin),
    Unknown(serde_json::Value),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Origin {
    version: u8,
    pub source_id: String,
    pub source_name: String,
    operation_id: String,
    baseline: String,
}

impl Instance {
    pub fn origin(&self) -> Option<&Origin> {
        match &self.branch {
            Some(Link::Current(origin))
                if origin.version == VERSION
                    && origin.source_id != self.id
                    && super::valid_id(&origin.source_id)
                    && super::valid_id(&origin.operation_id)
                    && digest_valid(&origin.baseline) =>
            {
                Some(origin)
            }
            _ => None,
        }
    }
}

// Library scans already hold the shared record lock. A child cannot acquire a
// visible record until its pending directory exists, and retirement is atomic.
pub(super) fn pending_ids(root: &Path) -> Result<std::collections::HashSet<String>, String> {
    let pending = root.join(STORE).join("pending");
    let mut ids = std::collections::HashSet::new();
    if exists(&pending)? {
        for entry in fs::read_dir(pending).map_err(message)? {
            if let Ok(name) = entry.map_err(message)?.file_name().into_string()
                && super::valid_id(&name)
            {
                ids.insert(name);
            }
        }
    }
    Ok(ids)
}

pub(crate) fn ensure_ready(root: &Path, row: &Instance) -> Result<(), String> {
    // A damaged or stripped origin must not let an unpublished child escape the gate.
    if exists(&root.join(STORE).join("pending").join(&row.id))? {
        return Err("Finish branch recovery before using this instance".into());
    }
    Ok(())
}

pub fn source_of(root: &Path, id: &str) -> Result<Option<Instance>, String> {
    let Some(origin) = family::family(root, id)?
        .origin
        .filter(|item| item.available)
    else {
        return Ok(None);
    };
    let source = super::lookup(&root.join("instances"), &origin.id)?;
    if source.archived
        || migration::legacy_player(root, &source)?
        || ensure_ready(root, &source).is_err()
    {
        return Ok(None);
    }
    Ok(Some(source))
}

pub struct Review {
    pub operation_id: String,
    pub confirmation: String,
    pub source_name: String,
    pub version: String,
    pub loader: Loader,
    pub bytes: u64,
    pub worlds: Vec<World>,
}
pub struct World {
    pub trial: bool,
    pub id: String,
    pub name: String,
    pub folder: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub source_id: String,
    pub operation_id: String,
    pub confirmation: String,
    pub name: String,
    pub world_ids: Vec<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reservation {
    version: u8,
    root: String,
    request: Request,
    target: String,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Baseline<E = inputs::Manifest> {
    version: u8,
    target: String,
    source_id: String,
    source_name: String,
    game_version: String,
    loader: Loader,
    environment: E,
    worlds: Vec<saves::Receipt>,
    world_environment: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Ready {
    version: u8,
    operation_id: String,
    binding: String,
    stage: String,
    baseline: String,
    record: String,
}

struct Source {
    game: PathBuf,
    guard: migration::GameGuard,
    row: Instance,
    configured_java: Option<PathBuf>,
    environment: inputs::Manifest,
    worlds: Vec<saves::Choice>,
    trusted: Vec<bool>,
    world_environment: Option<String>,
}

fn message(error: io::Error) -> String {
    error.to_string()
}
fn exists(path: &Path) -> Result<bool, String> {
    match preferences::checked_metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(message(e)),
    }
}
fn directory(path: &Path) -> Result<(), String> {
    match fs::create_dir(path) {
        Ok(()) => (),
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
        Err(e) => return Err(message(e)),
    }
    if !preferences::checked_metadata(path)
        .map_err(message)?
        .is_dir()
    {
        return Err(INVALID.into());
    }
    Ok(())
}
fn digest_valid(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|b| b.is_ascii_hexdigit())
}
fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn serialize(value: &impl Serialize) -> Result<Vec<u8>, String> {
    let bytes = serde_json::to_vec(value).map_err(|e| e.to_string())?;
    if bytes.len() as u64 > MAX {
        return Err("Branch manifest is too large".into());
    }
    Ok(bytes)
}
fn load<T: DeserializeOwned>(path: &Path, expected: Option<&str>) -> Result<T, String> {
    if !preferences::checked_metadata(path)
        .map_err(message)?
        .is_file()
        || !worlds::metadata(path).map_err(message)?.is_file()
    {
        return Err(INVALID.into());
    }
    let mut bytes = Vec::new();
    worlds::open_file(path, false)
        .map_err(message)?
        .take(MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(message)?;
    if bytes.len() as u64 > MAX || expected.is_some_and(|v| v != hash(&bytes)) {
        return Err(INVALID.into());
    }
    serde_json::from_slice(&bytes).map_err(|_| INVALID.into())
}
fn persist(path: &Path, value: &impl Serialize) -> Result<String, String> {
    let bytes = serialize(value)?;
    let dir = path.parent().unwrap();
    let mut file = tempfile::NamedTempFile::new_in(dir).map_err(message)?;
    file.write_all(&bytes).map_err(message)?;
    file.as_file().sync_all().map_err(message)?;
    file.persist_noclobber(path).map_err(|e| message(e.error))?;
    swap::sync_dir(dir).map_err(message)?;
    Ok(hash(&bytes))
}

fn settled(root: &Path, game: &Path, id: &str) -> Result<(), String> {
    if exists(&root.join("sessions").join(format!("{id}.json")))? {
        return Err("Settle the previous session before branching".into());
    }
    runtime::ensure_worlds_settled(game)?;
    mod_queue::ensure_settled(game)?;
    swap::ensure_settled(game)?;
    if exists(&game.join(run_config::RUN_ROOT))? && !run_config::conflicts(game)?.is_empty() {
        return Err("Resolve configuration conflicts before branching".into());
    }
    Ok(())
}

impl Source {
    // Resolve only a configured override. Automatic runtime discovery remains
    // a launch decision and review must never install or execute a JVM.
    fn configured_java(root: &Path, row: &Instance) -> Result<Option<PathBuf>, String> {
        let major = crate::manifest::java_major(&row.version).ok_or("Unsupported game version")?;
        row.java
            .configured(major, &preferences::read_file(root).map_err(message)?)
    }

    fn inspect(root: &Path, id: &str) -> Result<Self, String> {
        operation::checkpoint()?;
        let row = runtime::instance(root, id)?;
        super::settings(row.name.clone(), row.memory_mb)?;
        let games = preferences::games_path_read_only(root).map_err(message)?;
        let game = games.join(id);
        if exists(&game)?
            && !preferences::checked_metadata(&game)
                .map_err(message)?
                .is_dir()
        {
            return Err(CHANGED.into());
        }
        if !exists(&games)? && games != root.join("games") {
            return Err("Game storage unavailable".into());
        }
        let guard = migration::GameGuard::existing(root, &games, id)?;
        settled(root, &game, id)?;
        let configured_java = Self::configured_java(root, &row)?;
        row.launch.validate(row.memory_mb)?;
        if configured_java
            .as_deref()
            .is_some_and(|path| path.starts_with(&game))
            || row
                .java
                .args
                .iter()
                .any(|a| a.contains(game.to_string_lossy().as_ref()))
        {
            return Err("Use a Java configuration outside the source game".into());
        }
        if row.java.args.iter().any(|arg| {
            let Some(property) = arg.strip_prefix("-D") else {
                return false;
            };
            let key = property.split('=').next().unwrap().to_ascii_lowercase();
            [
                "password",
                "token",
                "credential",
                "authorization",
                "secret",
                "apikey",
                "api_key",
                "api-key",
            ]
            .iter()
            .any(|marker| key.contains(marker))
        }) {
            return Err(
                "Remove credential properties from the source instance’s JVM arguments and retry."
                    .into(),
            );
        }
        let environment = inputs::scan(&game)?;
        let worlds = saves::options(&game)?;
        let world_environment = (!worlds.is_empty())
            .then(|| world_trust::environment(&game, &row))
            .transpose()?;
        let trusted = permissions(root, &game, &worlds, world_environment.as_deref())?;
        let source = Self {
            trusted,
            world_environment,
            game,
            guard,
            row,
            configured_java,
            environment,
            worlds,
        };
        source.check(root)?;
        Ok(source)
    }
    fn check(&self, root: &Path) -> Result<(), String> {
        self.guard.verify().map_err(message)?;
        let id = &self.row.id;
        settled(root, &self.game, id)?;
        let current = runtime::instance(root, id)?;
        if self.game
            != preferences::games_path_read_only(root)
                .map_err(message)?
                .join(id)
            || current.name != self.row.name
            || current.version != self.row.version
            || current.loader != self.row.loader
            || current.memory_mb != self.row.memory_mb
            || current.java != self.row.java
            || current.launch != self.row.launch
            || Self::configured_java(root, &current)? != self.configured_java
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }
    fn confirmation(&self, root: &Path, operation_id: &str) -> Result<String, String> {
        let row = &self.row;
        Ok(hash(&serialize(&(
            "dimensions-branch-v1",
            operation_id,
            swap::instance_binding(root).map_err(message)?,
            &row.id,
            &row.name,
            &row.version,
            &row.loader,
            row.memory_mb,
            &row.java,
            &self.configured_java,
            row.launch,
            self.environment.digest()?,
            &self.worlds,
            &self.trusted,
            &self.world_environment,
        ))?))
    }
}

fn permissions(
    root: &Path,
    game: &Path,
    worlds: &[saves::Choice],
    env: Option<&str>,
) -> Result<Vec<bool>, String> {
    let Some(env) = env else {
        return Ok(Vec::new());
    };
    let saves = game.join("saves");
    let paths = worlds
        .iter()
        .map(|w| saves.join(&w.folder))
        .collect::<Vec<_>>();
    world_trust::permitted_many(
        root,
        &paths.iter().map(PathBuf::as_path).collect::<Vec<_>>(),
        env,
    )
}

pub fn review(root: &Path, id: &str) -> Result<Review, String> {
    let _storage = preferences::existing_storage(root)?;
    let source = Source::inspect(root, id)?;
    let operation_id = Uuid::now_v7().to_string();
    Ok(Review {
        confirmation: source.confirmation(root, &operation_id)?,
        operation_id,
        source_name: source.row.name,
        version: source.row.version,
        loader: source.row.loader,
        bytes: source.environment.bytes(),
        worlds: source
            .worlds
            .into_iter()
            .zip(source.trusted)
            .map(|(world, trusted)| World {
                trial: !trusted,
                id: world.id,
                name: world.name,
                folder: world.folder,
                bytes: world.bytes,
            })
            .collect(),
    })
}

fn read_baseline(root: &Path, link: &Origin) -> Result<Baseline, String> {
    baseline_in(&root.join(STORE).join(&link.operation_id), link)
}

fn baseline_in(dir: &Path, link: &Origin) -> Result<Baseline, String> {
    let baseline: Baseline = load(&dir.join("baseline.json"), Some(&link.baseline))?;
    if baseline.version != VERSION
        || baseline.source_id != link.source_id
        || baseline.source_name != link.source_name
    {
        return Err(INVALID.into());
    }
    Ok(baseline)
}

fn check_request(request: &mut Request) -> Result<(), String> {
    if !super::valid_id(&request.source_id)
        || !super::valid_id(&request.operation_id)
        || !digest_valid(&request.confirmation)
    {
        return Err(INVALID.into());
    }
    request.name = super::settings(std::mem::take(&mut request.name), 2048)?;
    request.world_ids.sort_unstable();
    request.world_ids.dedup();
    Ok(())
}
fn lock(store: &Path) -> Result<File, String> {
    let path = store.join(".lock");
    let guard = match File::create_new(&path) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            worlds::metadata(&path).map_err(message)?;
            worlds::open_file(&path, true).map_err(message)?
        }
        result => result.map_err(message)?,
    };
    guard.lock().map_err(message)?;
    Ok(guard)
}

impl Reservation {
    fn open(root: &Path, operation: &str) -> Result<Option<Self>, String> {
        let path = root.join(STORE).join(format!("{operation}.json"));
        if !exists(&path)? {
            return Ok(None);
        }
        let tx: Self = load(&path, None)?;
        if tx.version != VERSION
            || tx.request.operation_id != operation
            || !super::valid_id(&tx.target)
            || !super::valid_id(&tx.request.source_id)
            || tx.root != swap::instance_binding(root).map_err(message)?
        {
            return Err(INVALID.into());
        }
        Ok(Some(tx))
    }
    fn dir(&self, root: &Path) -> PathBuf {
        root.join(STORE).join(&self.request.operation_id)
    }
    fn pending(&self, root: &Path) -> PathBuf {
        root.join(STORE).join("pending").join(&self.target)
    }
    fn result(&self, root: &Path) -> Result<Option<Instance>, String> {
        let records = root.join("instances");
        let path = records.join(format!("{}.json", self.target));
        if !exists(&path)? {
            // The staged record is consumed by the no-replace move. Its absence
            // is a tombstone, even if the user removed the branch before ACK.
            if exists(&self.dir(root))?
                || (exists(&self.pending(root))?
                    && !exists(&self.pending(root).join(format!("{}.json", self.target)))?)
            {
                return Err(REMOVED.into());
            }
            return Ok(None);
        }
        let row = super::lookup(&records, &self.target)?;
        if migration::legacy_player(root, &row)? {
            return Err(INVALID.into());
        }
        let link = row.origin().ok_or(INVALID)?;
        if link.operation_id != self.request.operation_id
            || link.source_id != self.request.source_id
        {
            return Err(INVALID.into());
        }
        if exists(&self.pending(root))? {
            let ready: Ready = load(&self.pending(root).join("ready.json"), None)?;
            let published: Instance = load(&path, Some(&ready.record))?;
            if published != row {
                return Err(INVALID.into());
            }
            let game = preferences::games_path_read_only(root)
                .map_err(message)?
                .join(&self.target);
            let baseline = baseline_in(&self.pending(root), link)?;
            if ready.version != VERSION
                || ready.operation_id != self.request.operation_id
                || link.baseline != ready.baseline
                || baseline.target != row.id
                || swap::instance_binding(&game).map_err(message)? != ready.binding
            {
                return Err(INVALID.into());
            }
            let _guard = migration::GameGuard::existing(root, game.parent().unwrap(), &row.id)?;
            inputs::verify_copy(&game, &baseline.environment)?;
            let paths = saves::verify_copies(&game, &baseline.worlds)?;
            self.admit(root, &game, &row, &baseline, &paths)?;
            self.retire(root)?;
        }
        Ok(Some(row))
    }
    fn admit(
        &self,
        root: &Path,
        game: &Path,
        row: &Instance,
        baseline: &Baseline,
        paths: &[PathBuf],
    ) -> Result<(), String> {
        if paths.is_empty() {
            return Ok(());
        }
        let environment = world_trust::environment(game, row)?;
        if Some(&environment) != baseline.world_environment.as_ref() {
            return Err(CHANGED.into());
        }
        world_trust::admit_many(
            root,
            &paths.iter().map(PathBuf::as_path).collect::<Vec<_>>(),
            &environment,
        )
    }
    fn retire(&self, root: &Path) -> Result<(), String> {
        let pending = self.pending(root);
        if exists(&pending)? {
            worlds::move_new(&pending, &self.dir(root)).map_err(message)?;
            swap::sync_dir(pending.parent().unwrap()).map_err(message)?;
            swap::sync_dir(&root.join(STORE)).map_err(message)?;
        }
        Ok(())
    }
}

impl Reservation {
    fn child(&self, source: &Instance, baseline: String) -> Instance {
        Instance {
            id: self.target.clone(),
            name: self.request.name.clone(),
            version: source.version.clone(),
            loader: source.loader.clone(),
            memory_mb: source.memory_mb,
            java: source.java.clone(),
            launch: source.launch,
            icon: None,
            group: String::new(),
            archived: false,
            pinned: false,
            template: false,
            game_navigation: false,
            legacy_player: false,
            last_played: 0,
            last_target: None,
            branch: Some(Link::Current(Origin {
                version: VERSION,
                operation_id: self.request.operation_id.clone(),
                source_id: source.id.clone(),
                source_name: source.name.clone(),
                baseline,
            })),
        }
    }

    fn prepare(
        &self,
        root: &Path,
        source: &Source,
        selection: &saves::Selection,
    ) -> Result<(), String> {
        let games = source.game.parent().unwrap();
        directory(games)?;
        let stage = tempfile::Builder::new()
            .prefix(".dimensions-branch-")
            .tempdir_in(games)
            .map_err(message)?;
        let binding = swap::instance_binding(stage.path()).map_err(message)?;
        let prepared = || -> Result<(), String> {
            inputs::materialize(&source.game, stage.path(), &source.environment)?;
            let copies = selection.copy_to(stage.path())?;
            source.check(root)?;
            let row = &source.row;
            let metadata = tempfile::Builder::new()
                .prefix(".prepare-")
                .tempdir_in(root.join(STORE))
                .map_err(message)?;
            let baseline = Baseline {
                version: VERSION,
                target: self.target.clone(),
                source_id: row.id.clone(),
                source_name: row.name.clone(),
                game_version: row.version.clone(),
                loader: row.loader.clone(),
                environment: &source.environment,
                worlds: copies,
                world_environment: source.world_environment.clone(),
            };
            #[cfg(test)]
            tests::before_baseline(root)?;
            let digest = persist(&metadata.path().join("baseline.json"), &baseline)?;
            let child = self.child(row, digest.clone());
            let record = persist(
                &metadata.path().join(format!("{}.json", self.target)),
                &child,
            )?;
            let stage_name = stage
                .path()
                .file_name()
                .and_then(|s| s.to_str())
                .ok_or(INVALID)?;
            let ready = Ready {
                version: VERSION,
                operation_id: self.request.operation_id.clone(),
                binding: binding.clone(),
                stage: stage_name.into(),
                baseline: digest,
                record,
            };
            persist(&metadata.path().join("ready.json"), &ready)?;
            if swap::instance_binding(stage.path()).map_err(message)? != binding {
                return Err(INVALID.into());
            }
            inputs::verify(&source.game, &source.environment)?;
            selection.verify()?;
            source.check(root)?;
            swap::sync_dir(stage.path()).map_err(message)?;
            operation::commit()?;
            // Once pending is present the staged game belongs to recovery, not Drop.
            worlds::move_new(metadata.path(), &self.pending(root)).map_err(message)?;
            let _ = metadata.keep();
            Ok(())
        };
        if let Err(error) = prepared() {
            if swap::instance_binding(stage.path()).as_ref().ok() != Some(&binding) {
                let _ = stage.keep();
            }
            return Err(error);
        }
        let _ = stage.keep();
        swap::sync_dir(&root.join(STORE).join("pending")).map_err(message)?;
        #[cfg(test)]
        interrupt("prepared");
        Ok(())
    }
    fn publish(
        &self,
        root: &Path,
        source: &Source,
        selected: &saves::Selection,
    ) -> Result<Instance, String> {
        let pending = self.pending(root);
        let ready: Ready = load(&pending.join("ready.json"), None)?;
        if ready.version != VERSION
            || ready.operation_id != self.request.operation_id
            || !ready.stage.starts_with(".dimensions-branch-")
            || !worlds::valid_folder(&ready.stage)
        {
            return Err(INVALID.into());
        }
        let record_file = pending.join(format!("{}.json", self.target));
        let child: Instance = load(&record_file, Some(&ready.record))?;
        if child != self.child(&source.row, ready.baseline) {
            return Err(INVALID.into());
        }
        let baseline = baseline_in(&pending, child.origin().ok_or(INVALID)?)?;
        if baseline.target != child.id
            || baseline.environment != source.environment
            || baseline.worlds.len() != self.request.world_ids.len()
            || !baseline
                .worlds
                .iter()
                .map(|w| &w.source_id)
                .eq(&self.request.world_ids)
        {
            return Err(INVALID.into());
        }
        let games = source.game.parent().unwrap();
        let stage = games.join(&ready.stage);
        let target = games.join(&self.target);
        if exists(&stage)? {
            if swap::instance_binding(&stage).map_err(message)? != ready.binding || exists(&target)?
            {
                return Err(INVALID.into());
            }
            worlds::move_new(&stage, &target).map_err(message)?;
            swap::sync_dir(games).map_err(message)?;
        }
        #[cfg(test)]
        interrupt("directory");
        if swap::instance_binding(&target).map_err(message)? != ready.binding {
            return Err(INVALID.into());
        }
        inputs::verify_copy(&target, &source.environment)?;
        let copies = saves::verify_copies(&target, &baseline.worlds)?;
        if baseline.world_environment != source.world_environment
            || permissions(
                root,
                &source.game,
                &source.worlds,
                source.world_environment.as_deref(),
            )? != source.trusted
        {
            return Err(CHANGED.into());
        }
        if !copies.is_empty()
            && Some(world_trust::environment(&target, &child)?) != source.world_environment
        {
            return Err(CHANGED.into());
        }
        selected.verify()?;
        source.check(root)?;
        let records = root.join("instances");
        let _lock = super::edit_lock(&records).map_err(message)?;
        let current = super::load(&records, &source.row.id)?.instance;
        if current.archived
            || migration::legacy_player(root, &current)?
            || self.child(&current, String::new()) != self.child(&source.row, String::new())
            || swap::instance_binding(&target).map_err(message)? != ready.binding
        {
            return Err(CHANGED.into());
        }
        #[cfg(test)]
        interrupt("before-record");
        worlds::move_new(&record_file, &records.join(format!("{}.json", child.id)))
            .map_err(message)?;
        #[cfg(test)]
        interrupt("after-record");
        swap::sync_dir(&records).map_err(message)?;
        self.admit(root, &target, &child, &baseline, &copies)?;
        self.retire(root)?;
        Ok(child)
    }
}

fn resume(root: &Path, tx: Reservation, first: bool) -> Result<Instance, String> {
    if !first && let Some(result) = tx.result(root)? {
        return Ok(result);
    }
    // Establish an actual lock on a previously unlaunched game. The read-only
    // review must never create this file. An absent game is fenced by the
    // storage lease and rechecked before publishing the empty environment.
    let game = preferences::games_path_read_only(root)
        .map_err(message)?
        .join(&tx.request.source_id);
    if exists(&game)? && !exists(&game.join("runtime.lock"))? {
        runtime::instance(root, &tx.request.source_id)?;
        File::create_new(game.join("runtime.lock")).map_err(message)?;
    }
    let source = Source::inspect(root, &tx.request.source_id)?;
    if source.confirmation(root, &tx.request.operation_id)? != tx.request.confirmation {
        return Err(CHANGED.into());
    }
    let selection = saves::capture(&source.game, &source.worlds, &tx.request.world_ids)?;
    if first {
        persist(
            &root
                .join(STORE)
                .join(format!("{}.json", tx.request.operation_id)),
            &tx,
        )?;
    }
    if !exists(&tx.pending(root))? {
        tx.prepare(root, &source, &selection)?;
    } else {
        operation::commit()?;
    }
    tx.publish(root, &source, &selection)
}

pub fn create(root: &Path, mut request: Request) -> Result<Instance, String> {
    check_request(&mut request)?;
    operation::checkpoint()?;
    let _stable = preferences::storage(root, false)?;
    let store = root.join(STORE);
    directory(&store)?;
    let _writer = lock(&store)?;
    operation::checkpoint()?;
    directory(&store.join("pending"))?;
    if let Some(tx) = Reservation::open(root, &request.operation_id)? {
        if tx.request != request {
            return Err(MISMATCH.into());
        }
        return resume(root, tx, false);
    }
    let tx = Reservation {
        version: VERSION,
        root: swap::instance_binding(root).map_err(message)?,
        request,
        target: Uuid::now_v7().to_string(),
    };
    if exists(&tx.pending(root))? || exists(&tx.dir(root))? {
        return Err(INVALID.into());
    }
    resume(root, tx, true)
}

/// Run only from a recovery entry point, never during library browsing.
pub fn recover(root: &Path) -> Result<(), String> {
    let store = root.join(STORE);
    let pending = store.join("pending");
    if !exists(&pending)? {
        return Ok(());
    }
    let _stable = preferences::storage(root, false)?;
    let _writer = lock(&store)?;
    let mut errors = Vec::new();
    let mut entries = Vec::new();
    for item in fs::read_dir(&pending).map_err(message)? {
        match item {
            Ok(item) => entries.push(item),
            Err(e) => errors.push(message(e)),
        }
    }
    entries.sort_unstable_by_key(|entry| entry.file_name());
    for entry in entries {
        let name = entry.file_name();
        let result = (|| -> Result<(), String> {
            let target = name.to_str().ok_or(INVALID)?;
            if !super::valid_id(target) || !entry.file_type().map_err(message)?.is_dir() {
                return Err(INVALID.into());
            }
            let ready: Ready = load(&entry.path().join("ready.json"), None)?;
            if ready.version != VERSION || !super::valid_id(&ready.operation_id) {
                return Err(INVALID.into());
            }
            let tx = Reservation::open(root, &ready.operation_id)?.ok_or(INVALID)?;
            if tx.target != target {
                return Err(INVALID.into());
            }
            resume(root, tx, false).map(drop)
        })();
        if let Err(reason) = result {
            errors.push(format!("{}: {reason}", name.to_string_lossy()));
        }
    }
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("Branch recovery failed: {}", errors.join("; ")))
    }
}

#[cfg(test)]
#[expect(
    clippy::exit,
    reason = "A child must leave unpublished staging and pending receipts untouched at a crash boundary"
)]
fn interrupt(point: &str) {
    if std::env::var("DIMENSIONS_BRANCH_CHECKPOINT").as_deref() == Ok(point)
        && std::env::var_os("DIMENSIONS_BRANCH_TEST_ROOT").is_some()
    {
        std::process::exit(77);
    }
}
