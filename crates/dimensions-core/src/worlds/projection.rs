use super::{lock_session, metadata, move_new, open_file, valid_folder};
use crate::world_index::scan::world_id;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{self, ErrorKind, Read, Write},
    path::{Component, Path, PathBuf},
};
use tempfile::NamedTempFile;
use uuid::Uuid;

const MANIFEST: &str = "projection.json";
const INTENT: &str = "projection-intent.json";
const PUBLISH_INTENT: &str = "projection-publish-intent.json";
const ARCHIVE_INTENT: &str = "projection-archive-intent.json";

#[cfg(all(test, target_os = "macos"))]
static COW_COPIES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Status {
    Unchanged,
    Updated,
    New,
    Conflict,
    Archived,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Published {
    pub folder: String,
    pub projected_id: String,
    pub original_id: Option<String>,
    /// Physical identity of the directory eligible for admission after verification.
    pub published_id: Option<String>,
    pub status: Status,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Baseline {
    folder: String,
    original_id: String,
    projected_id: String,
    original_level_id: String,
    projected_level_id: String,
    original: Tree,
    projected: Tree,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Tree(BTreeMap<String, String>);

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    worlds: Vec<Baseline>,
    #[serde(default)]
    completed: BTreeMap<String, Receipt>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    published: Option<Vec<Published>>,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Receipt {
    published: Published,
    tree: Tree,
    level_id: Option<String>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Intent {
    folder: String,
    original_id: String,
    projected_id: String,
    original_level_id: String,
    target_level_id: String,
    stage_id: String,
    stage: String,
    archive: String,
    original: Tree,
    target: Tree,
    phase: IntentPhase,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct PublishIntent {
    request: Publication,
    stage: String,
    stage_id: String,
    level_id: String,
    tree: Tree,
    folder: String,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Publication {
    key: String,
    preferred: String,
    projected_id: String,
    original_id: Option<String>,
    status: Status,
}

struct Writeback<'a> {
    folder: &'a str,
    original_id: &'a str,
    projected_id: &'a str,
    original_level_id: &'a str,
    projected_level_id: &'a str,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ArchiveIntent {
    source_folder: String,
    archive_folder: String,
    original_id: String,
    projected_id: String,
    level_id: String,
    tree: Tree,
}

#[derive(Serialize, Deserialize, PartialEq, Eq)]
enum IntentPhase {
    Evacuate,
    Install,
}

/// Creates isolated run copies for exactly the allowed save folders.
pub fn prepare(game: &Path, run: &Path, allowed: &[String]) -> Result<(), String> {
    directory(game).map_err(|e| e.to_string())?;
    directory(run).map_err(|e| e.to_string())?;
    let saves = run.join("saves");
    directory(&saves).map_err(|e| e.to_string())?;
    let state = state_root(run)?;
    if exists(&state.join(MANIFEST)).map_err(|e| e.to_string())? {
        return Err("World projection is already prepared".into());
    }
    let mut unique = BTreeSet::new();
    let mut worlds = Vec::new();
    for folder in allowed {
        if !valid_folder(folder) || !unique.insert(folder.clone()) {
            return Err("Invalid projected world folder".into());
        }
        let source = game.join("saves").join(folder);
        directory(&source).map_err(|e| e.to_string())?;
        let _session = lock_session(&source.join("session.lock")).map_err(|e| e.to_string())?;
        let original_id = world_id(&source).map_err(|e| e.to_string())?;
        let original = fingerprint(&source).map_err(|e| e.to_string())?;
        let original_level_id = level_identity(&source).map_err(|e| e.to_string())?;
        let destination = saves.join(folder);
        copy_tree(&source, &destination).map_err(|e| e.to_string())?;
        let after = fingerprint(&source).map_err(|e| e.to_string())?;
        if after != original {
            return Err("World changed while preparing projection".into());
        }
        let projected = fingerprint(&destination).map_err(|e| e.to_string())?;
        if projected != original {
            return Err("Projected world verification failed".into());
        }
        worlds.push(Baseline {
            folder: folder.clone(),
            original_id,
            projected_id: world_id(&destination).map_err(|e| e.to_string())?,
            original_level_id,
            projected_level_id: level_identity(&destination).map_err(|e| e.to_string())?,
            original,
            projected,
        });
    }
    store(
        &state.join(MANIFEST),
        &Manifest {
            version: 1,
            worlds,
            completed: BTreeMap::new(),
            published: None,
        },
    )
    .map_err(|e| e.to_string())
}

/// Reconciles a stopped run. Repeated calls return the same publication report.
pub fn merge(game: &Path, run: &Path, allow_archive: bool) -> Result<Vec<Published>, String> {
    directory(game).map_err(|e| e.to_string())?;
    directory(run).map_err(|e| e.to_string())?;
    let state = state_root(run)?;
    let path = state.join(MANIFEST);
    let mut manifest: Manifest = load(&path).map_err(|e| e.to_string())?;
    if manifest.version != 1 {
        return Err("Unsupported world projection manifest".into());
    }
    if let Some(published) = manifest.published {
        return Ok(published);
    }
    if let Some((key, published)) = recover_archive(game, &state).map_err(|e| e.to_string())? {
        manifest
            .completed
            .insert(key, receipt(game, published).map_err(|e| e.to_string())?);
        store(&path, &manifest).map_err(|e| e.to_string())?;
        fs::remove_file(state.join(ARCHIVE_INTENT)).map_err(|e| e.to_string())?;
    }
    if let Some((key, published)) = recover_publication(game, &state).map_err(|e| e.to_string())? {
        manifest
            .completed
            .insert(key, receipt(game, published).map_err(|e| e.to_string())?);
        store(&path, &manifest).map_err(|e| e.to_string())?;
        fs::remove_file(state.join(PUBLISH_INTENT)).map_err(|e| e.to_string())?;
    }
    if let Some(intent) = recover_intent(game, &state).map_err(|e| e.to_string())? {
        let published = Published {
            folder: intent.folder.clone(),
            projected_id: intent.projected_id,
            original_id: Some(intent.original_id.clone()),
            published_id: Some(intent.original_id),
            status: Status::Updated,
        };
        manifest.completed.insert(
            intent.folder,
            receipt(game, published).map_err(|e| e.to_string())?,
        );
        store(&path, &manifest).map_err(|e| e.to_string())?;
        fs::remove_file(state.join(INTENT)).map_err(|e| e.to_string())?;
    }
    let mut result = Vec::new();
    for baseline in &manifest.worlds {
        let published = if let Some(receipt) = manifest.completed.get(&baseline.folder) {
            receipt.published.clone()
        } else {
            let projected = run.join("saves").join(&baseline.folder);
            let pending = if exists(&projected).map_err(|e| e.to_string())? {
                Some(fingerprint(&projected).map_err(|e| e.to_string())?)
            } else {
                None
            };
            ensure_receipt_capacity(&manifest, &baseline.folder, pending.as_ref())
                .map_err(|e| e.to_string())?;
            let published =
                merge_one(game, run, &state, baseline, allow_archive).map_err(|e| e.to_string())?;
            manifest.completed.insert(
                baseline.folder.clone(),
                receipt(game, published.clone()).map_err(|e| e.to_string())?,
            );
            store(&path, &manifest).map_err(|e| e.to_string())?;
            for marker in [INTENT, PUBLISH_INTENT, ARCHIVE_INTENT] {
                if exists(&state.join(marker)).map_err(|e| e.to_string())? {
                    fs::remove_file(state.join(marker)).map_err(|e| e.to_string())?;
                }
            }
            published
        };
        result.push(published);
    }
    let known: BTreeSet<_> = manifest
        .worlds
        .iter()
        .map(|row| row.folder.as_str())
        .collect();
    for entry in fs::read_dir(run.join("saves")).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let folder = entry
            .file_name()
            .into_string()
            .map_err(|_| "Invalid projected world folder")?;
        if known.contains(folder.as_str()) {
            continue;
        }
        if !valid_folder(&folder) || !metadata(&entry.path()).map_err(|e| e.to_string())?.is_dir() {
            return Err("Unexpected entry in projected saves".into());
        }
        let _session =
            lock_session(&entry.path().join("session.lock")).map_err(|e| e.to_string())?;
        let projected_id = world_id(&entry.path()).map_err(|e| e.to_string())?;
        let key = format!("new:{projected_id}");
        if let Some(receipt) = manifest.completed.get(&key) {
            result.push(receipt.published.clone());
            continue;
        }
        let pending = fingerprint(&entry.path()).map_err(|e| e.to_string())?;
        ensure_receipt_capacity(&manifest, &key, Some(&pending)).map_err(|e| e.to_string())?;
        let published = publish_independent(
            game,
            &state,
            &entry.path(),
            Publication {
                key: key.clone(),
                preferred: folder,
                projected_id,
                original_id: None,
                status: Status::New,
            },
        )
        .map_err(|e| e.to_string())?;
        manifest.completed.insert(
            key,
            receipt(game, published.clone()).map_err(|e| e.to_string())?,
        );
        store(&path, &manifest).map_err(|e| e.to_string())?;
        fs::remove_file(state.join(PUBLISH_INTENT)).map_err(|e| e.to_string())?;
        result.push(published);
    }
    manifest.published = Some(result.clone());
    store(&path, &manifest).map_err(|e| e.to_string())?;
    Ok(result)
}

/// Revalidates the physical destination and exact persisted writeback receipt.
#[cfg(test)]
pub fn verified(game: &Path, run: &Path, published: &Published) -> Result<bool, String> {
    verified_many(game, run, std::slice::from_ref(published)).map(|mut rows| rows.pop().unwrap())
}

/// Revalidates several publication receipts with one bounded manifest read.
pub fn verified_many(
    game: &Path,
    run: &Path,
    published: &[Published],
) -> Result<Vec<bool>, String> {
    let manifest: Manifest = load(&state_root(run)?.join(MANIFEST)).map_err(|e| e.to_string())?;
    published
        .iter()
        .map(|published| verify_one(game, &manifest, published).map_err(|e| e.to_string()))
        .collect()
}

fn verify_one(game: &Path, manifest: &Manifest, published: &Published) -> io::Result<bool> {
    if !matches!(
        published.status,
        Status::New | Status::Updated | Status::Conflict
    ) || published.published_id.is_none()
    {
        return Ok(false);
    }
    let Some(receipt) = manifest
        .completed
        .values()
        .find(|receipt| &receipt.published == published)
    else {
        return Ok(false);
    };
    let target = game.join("saves").join(&published.folder);
    let _lock = lock_session(&target.join("session.lock"))?;
    Ok(
        world_id(&target)? == published.published_id.as_deref().unwrap()
            && fingerprint(&target)? == receipt.tree
            && Some(level_identity(&target)?) == receipt.level_id,
    )
}

fn ensure_receipt_capacity(manifest: &Manifest, key: &str, tree: Option<&Tree>) -> io::Result<()> {
    let mut candidate = manifest.clone();
    let padding = "x".repeat(512);
    candidate.completed.insert(
        key.into(),
        Receipt {
            published: Published {
                folder: padding.clone(),
                projected_id: padding.clone(),
                original_id: Some(padding.clone()),
                published_id: tree.map(|_| padding.clone()),
                status: Status::Conflict,
            },
            tree: tree.cloned().unwrap_or_else(|| Tree(BTreeMap::new())),
            level_id: tree.map(|_| padding),
        },
    );
    serialized(&candidate).map(|_| ())
}

fn receipt(game: &Path, published: Published) -> io::Result<Receipt> {
    let tree = if published.published_id.is_some() {
        fingerprint(&game.join("saves").join(&published.folder))?
    } else {
        Tree(BTreeMap::new())
    };
    let level_id = if published.published_id.is_some() {
        Some(level_identity(&game.join("saves").join(&published.folder))?)
    } else {
        None
    };
    Ok(Receipt {
        published,
        tree,
        level_id,
    })
}

fn merge_one(
    game: &Path,
    run: &Path,
    state: &Path,
    row: &Baseline,
    allow_archive: bool,
) -> io::Result<Published> {
    let original = game.join("saves").join(&row.folder);
    let projected = run.join("saves").join(&row.folder);
    let projected_exists = exists(&projected)?;
    let original_exists = exists(&original)?;
    let _original_lock = if original_exists {
        Some(lock_session(&original.join("session.lock"))?)
    } else {
        None
    };
    let _projected_lock = if projected_exists {
        Some(lock_session(&projected.join("session.lock"))?)
    } else {
        None
    };
    let original_same = original_exists
        && world_id(&original)? == row.original_id
        && level_identity(&original)? == row.original_level_id
        && fingerprint(&original)? == row.original;
    if !projected_exists {
        if original_same && allow_archive {
            let folder = archive_world(game, state, &original, &row.folder, row)?;
            return Ok(Published {
                folder,
                projected_id: row.projected_id.clone(),
                original_id: Some(row.original_id.clone()),
                published_id: None,
                status: Status::Archived,
            });
        }
        return Ok(Published {
            folder: row.folder.clone(),
            projected_id: row.projected_id.clone(),
            original_id: Some(row.original_id.clone()),
            published_id: None,
            status: Status::Conflict,
        });
    }
    let current_projected_id = world_id(&projected)?;
    let projected_tree = fingerprint(&projected)?;
    let current_projected_level_id = level_identity(&projected)?;
    if current_projected_id == row.projected_id
        && current_projected_level_id == row.projected_level_id
        && projected_tree == row.projected
    {
        return Ok(Published {
            folder: row.folder.clone(),
            projected_id: current_projected_id,
            original_id: Some(row.original_id.clone()),
            published_id: None,
            status: Status::Unchanged,
        });
    }
    if current_projected_id == row.projected_id
        && current_projected_level_id == row.projected_level_id
        && original_same
    {
        write_back(
            state,
            &original,
            &projected,
            Writeback {
                folder: &row.folder,
                original_id: &row.original_id,
                projected_id: &current_projected_id,
                original_level_id: &row.original_level_id,
                projected_level_id: &current_projected_level_id,
            },
        )?;
        return Ok(Published {
            folder: row.folder.clone(),
            projected_id: current_projected_id,
            original_id: Some(row.original_id.clone()),
            published_id: Some(row.original_id.clone()),
            status: Status::Updated,
        });
    }
    publish_independent(
        game,
        state,
        &projected,
        Publication {
            key: row.folder.clone(),
            preferred: row.folder.clone(),
            projected_id: current_projected_id,
            original_id: Some(row.original_id.clone()),
            status: Status::Conflict,
        },
    )
}

fn write_back(
    state: &Path,
    original: &Path,
    projected: &Path,
    request: Writeback<'_>,
) -> io::Result<()> {
    let stage_name = format!("projection-stage-{}", Uuid::now_v7());
    let archive_name = format!("physical/{}-{}", request.original_id, Uuid::now_v7());
    let stage = state.join(&stage_name);
    let archive = state.join(&archive_name);
    copy_tree(projected, &stage)?;
    fs::create_dir_all(archive.parent().expect("archive has parent"))?;
    fs::create_dir(&archive)?;
    let original_tree = fingerprint(original)?;
    let target_tree = fingerprint(projected)?;
    let stage_id = world_id(&stage)?;
    let staged_level_id = level_identity(&stage)?;
    if staged_level_id == request.projected_level_id {
        return Err(io::Error::other(
            "Projected stage reused source file identity",
        ));
    }
    let mut intent = Intent {
        folder: request.folder.into(),
        original_id: request.original_id.into(),
        projected_id: request.projected_id.into(),
        original_level_id: request.original_level_id.into(),
        target_level_id: staged_level_id,
        stage_id,
        stage: stage_name,
        archive: archive_name,
        original: original_tree,
        target: target_tree,
        phase: IntentPhase::Evacuate,
    };
    store(&state.join(INTENT), &intent)?;
    complete_intent(original, state, &mut intent)
}

fn recover_intent(game: &Path, state: &Path) -> io::Result<Option<Intent>> {
    let path = state.join(INTENT);
    if !exists(&path)? {
        return Ok(None);
    }
    let mut intent: Intent = load(&path)?;
    if !valid_folder(&intent.folder)
        || !private_name(&intent.stage, "projection-stage-")
        || !archive_name(&intent.archive, &intent.original_id)
    {
        return Err(io::Error::other("Invalid projection transaction"));
    }
    let original = game.join("saves").join(&intent.folder);
    if world_id(&original)? != intent.original_id {
        return Err(io::Error::other(
            "Original world changed during projection transaction",
        ));
    }
    let _lock = lock_session(&original.join("session.lock"))?;
    complete_intent(&original, state, &mut intent)?;
    Ok(Some(intent))
}

fn complete_intent(original: &Path, state: &Path, intent: &mut Intent) -> io::Result<()> {
    let stage = state.join(&intent.stage);
    let archive = state.join(&intent.archive);
    directory(&archive)?;
    if world_id(original)? != intent.original_id {
        return Err(io::Error::other(
            "Original world identity changed during writeback",
        ));
    }
    if !exists(&stage)? {
        if fingerprint(original)? == intent.target
            && level_identity(original)? == intent.target_level_id
            && fingerprint(&archive)? == intent.original
            && level_identity(&archive)? == intent.original_level_id
        {
            return Ok(());
        }
        return Err(io::Error::other("Projection transaction stage is missing"));
    }
    directory(&stage)?;
    if world_id(&stage)? != intent.stage_id {
        return Err(io::Error::other("Projection transaction stage changed"));
    }
    if intent.phase == IntentPhase::Evacuate {
        if combined_tree(original, &archive)? != intent.original
            || level_identity_across(original, &archive)? != intent.original_level_id
        {
            return Err(io::Error::other("Original world changed during writeback"));
        }
        for name in top_names(&intent.original) {
            let from = original.join(&name);
            if exists(&from)? {
                move_new(&from, &archive.join(&name))?;
            }
        }
        if fingerprint(&archive)? != intent.original
            || level_identity(&archive)? != intent.original_level_id
        {
            return Err(io::Error::other(
                "Original world evacuation failed verification",
            ));
        }
        intent.phase = IntentPhase::Install;
        store(&state.join(INTENT), intent)?;
    }
    if combined_tree(original, &stage)? != intent.target
        || level_identity_across(original, &stage)? != intent.target_level_id
    {
        return Err(io::Error::other("Projected stage changed during writeback"));
    }
    for name in top_names(&intent.target) {
        let from = stage.join(&name);
        if exists(&from)? {
            move_new(&from, &original.join(&name))?;
        }
    }
    if fingerprint(original)? != intent.target
        || level_identity(original)? != intent.target_level_id
    {
        return Err(io::Error::other("Projected writeback verification failed"));
    }
    fs::remove_dir(stage)?;
    Ok(())
}

fn combined_tree(first: &Path, second: &Path) -> io::Result<Tree> {
    let mut combined = fingerprint(first)?.0;
    for (name, hash) in fingerprint(second)?.0 {
        if combined.insert(name, hash).is_some() {
            return Err(io::Error::other(
                "Projection transaction contains duplicate content",
            ));
        }
    }
    Ok(Tree(combined))
}

fn level_identity_across(first: &Path, second: &Path) -> io::Result<String> {
    let first_level = exists(&first.join("level.dat"))?;
    let second_level = exists(&second.join("level.dat"))?;
    match (first_level, second_level) {
        (true, false) => level_identity(first),
        (false, true) => level_identity(second),
        _ => Err(io::Error::other(
            "Projection transaction has invalid world data",
        )),
    }
}

fn private_name(name: &str, prefix: &str) -> bool {
    name.starts_with(prefix)
        && !name[prefix.len()..].is_empty()
        && !name.contains(['/', '\\'])
        && !name.chars().any(char::is_control)
}

fn archive_name(name: &str, id: &str) -> bool {
    name.strip_prefix("physical/")
        .is_some_and(|leaf| private_name(leaf, &format!("{id}-")))
}

fn top_names(tree: &Tree) -> BTreeSet<String> {
    tree.0
        .keys()
        .filter_map(|path| path.split('/').next())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect()
}

fn recover_publication(game: &Path, state: &Path) -> io::Result<Option<(String, Published)>> {
    let path = state.join(PUBLISH_INTENT);
    if !exists(&path)? {
        return Ok(None);
    }
    let intent: PublishIntent = load(&path)?;
    if !valid_folder(&intent.folder)
        || !private_name(&intent.stage, "projection-publish-")
        || !matches!(intent.request.status, Status::New | Status::Conflict)
    {
        return Err(io::Error::other(
            "Invalid projection publication transaction",
        ));
    }
    let stage = state.join(&intent.stage);
    let target = game.join("saves").join(&intent.folder);
    if exists(&stage)? {
        if world_id(&stage)? != intent.stage_id
            || level_identity(&stage)? != intent.level_id
            || fingerprint(&stage)? != intent.tree
            || exists(&target)?
        {
            return Err(io::Error::other("Projection publication stage changed"));
        }
        move_new(&stage, &target)?;
    }
    directory(&target)?;
    let published_id = world_id(&target)?;
    if published_id != intent.stage_id
        || level_identity(&target)? != intent.level_id
        || fingerprint(&target)? != intent.tree
    {
        return Err(io::Error::other(
            "Projection publication destination changed",
        ));
    }
    Ok(Some((
        intent.request.key,
        Published {
            folder: intent.folder,
            projected_id: intent.request.projected_id,
            original_id: intent.request.original_id,
            published_id: Some(published_id),
            status: intent.request.status,
        },
    )))
}

fn publish_independent(
    game: &Path,
    state: &Path,
    source: &Path,
    request: Publication,
) -> io::Result<Published> {
    let saves = game.join("saves");
    fs::create_dir_all(&saves)?;
    let stage_name = format!("projection-publish-{}", Uuid::now_v7());
    let stage = state.join(&stage_name);
    copy_tree(source, &stage)?;
    let mut index = 1_u32;
    loop {
        let folder = if request.status == Status::New && index == 1 {
            request.preferred.clone()
        } else if index == 1 {
            format!("{} (Recovered)", request.preferred)
        } else {
            format!("{} (Recovered {index})", request.preferred)
        };
        if !valid_folder(&folder) {
            return Err(io::Error::other("Projected world name is too long"));
        }
        let target = saves.join(&folder);
        if exists(&target)? {
            index += 1;
            continue;
        }
        let intent = PublishIntent {
            request: request.clone(),
            stage: stage_name.clone(),
            stage_id: world_id(&stage)?,
            level_id: level_identity(&stage)?,
            tree: fingerprint(&stage)?,
            folder: folder.clone(),
        };
        store(&state.join(PUBLISH_INTENT), &intent)?;
        match move_new(&stage, &target) {
            Ok(()) => {
                return Ok(Published {
                    folder,
                    projected_id: request.projected_id,
                    original_id: request.original_id,
                    published_id: Some(world_id(&target)?),
                    status: request.status,
                });
            }
            Err(e) if e.kind() == ErrorKind::AlreadyExists => index += 1,
            Err(e) => return Err(e),
        }
    }
}

fn recover_archive(game: &Path, state: &Path) -> io::Result<Option<(String, Published)>> {
    let path = state.join(ARCHIVE_INTENT);
    if !exists(&path)? {
        return Ok(None);
    }
    let intent: ArchiveIntent = load(&path)?;
    if !valid_folder(&intent.source_folder) || !valid_folder(&intent.archive_folder) {
        return Err(io::Error::other("Invalid projection archive transaction"));
    }
    let source = game.join("saves").join(&intent.source_folder);
    let target = game.join("backups").join(&intent.archive_folder);
    if exists(&source)? {
        if world_id(&source)? != intent.original_id
            || level_identity(&source)? != intent.level_id
            || fingerprint(&source)? != intent.tree
            || exists(&target)?
        {
            return Err(io::Error::other("World changed during archive transaction"));
        }
        move_new(&source, &target)?;
    }
    if world_id(&target)? != intent.original_id
        || level_identity(&target)? != intent.level_id
        || fingerprint(&target)? != intent.tree
    {
        return Err(io::Error::other("Archived world identity changed"));
    }
    Ok(Some((
        intent.source_folder,
        Published {
            folder: intent.archive_folder,
            projected_id: intent.projected_id,
            original_id: Some(intent.original_id),
            published_id: None,
            status: Status::Archived,
        },
    )))
}

fn archive_world(
    game: &Path,
    state: &Path,
    world: &Path,
    preferred: &str,
    baseline: &Baseline,
) -> io::Result<String> {
    let backups = game.join("backups");
    fs::create_dir_all(&backups)?;
    for index in 1_u32.. {
        let folder = if index == 1 {
            format!("{preferred} (Deleted by game)")
        } else {
            format!("{preferred} (Deleted by game {index})")
        };
        let target = backups.join(&folder);
        if exists(&target)? {
            continue;
        }
        store(
            &state.join(ARCHIVE_INTENT),
            &ArchiveIntent {
                source_folder: preferred.into(),
                archive_folder: folder.clone(),
                original_id: baseline.original_id.clone(),
                projected_id: baseline.projected_id.clone(),
                level_id: baseline.original_level_id.clone(),
                tree: baseline.original.clone(),
            },
        )?;
        match move_new(world, &target) {
            Ok(()) => return Ok(folder),
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

fn copy_tree(source: &Path, destination: &Path) -> io::Result<()> {
    directory(source)?;
    fs::create_dir(destination)?;
    copy_children(source, destination, true)?;
    if fingerprint(source)? != fingerprint(destination)? {
        return Err(io::Error::other("Projected world verification failed"));
    }
    Ok(())
}

fn copy_children(source: &Path, destination: &Path, root: bool) -> io::Result<()> {
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        if root && entry.file_name() == "session.lock" {
            continue;
        }
        let meta = metadata(&entry.path())?;
        let to = destination.join(entry.file_name());
        if meta.is_dir() {
            fs::create_dir(&to)?;
            copy_children(&entry.path(), &to, false)?;
        } else if meta.is_file() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.nlink() != 1 {
                    return Err(io::Error::other("Unexpected hard link in world"));
                }
            }
            copy_file(&entry.path(), &to, meta.len())?;
        } else {
            return Err(io::Error::other("Unexpected special file in world"));
        }
    }
    Ok(())
}

fn copy_file(source: &Path, destination: &Path, len: u64) -> io::Result<()> {
    #[cfg(target_os = "macos")]
    {
        use std::{ffi::CString, os::unix::ffi::OsStrExt};
        unsafe extern "C" {
            fn clonefile(src: *const libc::c_char, dst: *const libc::c_char, flags: u32) -> i32;
        }
        let src = CString::new(source.as_os_str().as_bytes()).map_err(io::Error::other)?;
        let dst = CString::new(destination.as_os_str().as_bytes()).map_err(io::Error::other)?;
        // SAFETY: Both C strings are valid for this synchronous call; destination is new.
        if unsafe { clonefile(src.as_ptr(), dst.as_ptr(), 0) } == 0 {
            #[cfg(test)]
            COW_COPIES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            return Ok(());
        }
        // Never clean an unknown destination after failure: EEXIST may belong to
        // an external writer. The exclusive fallback below preserves and rejects it.
    }
    let mut input = open_file(source, false)?;
    let mut output = File::options()
        .write(true)
        .create_new(true)
        .open(destination)?;
    if io::copy(
        &mut Read::by_ref(&mut input).take(len.saturating_add(1)),
        &mut output,
    )? != len
    {
        return Err(io::Error::other("World changed while copying"));
    }
    output.sync_all()
}

pub(super) fn level_identity(world: &Path) -> io::Result<String> {
    let path = world.join("level.dat");
    let file = open_file(&path, false)?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        return Err(io::Error::other("Missing world data"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        Ok(format!("{:x}-{:x}", meta.dev(), meta.ino()))
    }
    #[cfg(windows)]
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Storage::FileSystem::{
            BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT, GetFileInformationByHandle,
        };
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: The file handle and output buffer live through this synchronous query.
        if unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0 {
            return Err(io::Error::last_os_error());
        }
        if info.dwFileAttributes & FILE_ATTRIBUTE_REPARSE_POINT != 0 || info.nNumberOfLinks != 1 {
            return Err(io::Error::other("Unexpected link in world"));
        }
        return Ok(format!(
            "{:x}-{:x}",
            info.dwVolumeSerialNumber,
            (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow)
        ));
    }
    #[cfg(not(any(unix, windows)))]
    Err(io::Error::other("Cannot identify world data storage"))
}

fn fingerprint(root: &Path) -> io::Result<Tree> {
    let mut tree = BTreeMap::new();
    fingerprint_children(root, root, true, &mut tree)?;
    Ok(Tree(tree))
}

fn fingerprint_children(
    root: &Path,
    path: &Path,
    top: bool,
    tree: &mut BTreeMap<String, String>,
) -> io::Result<()> {
    for entry in fs::read_dir(path)? {
        let entry = entry?;
        if top && entry.file_name() == "session.lock" {
            continue;
        }
        let meta = metadata(&entry.path())?;
        let relative = entry
            .path()
            .strip_prefix(root)
            .map_err(io::Error::other)?
            .to_path_buf();
        let key = clean_relative(&relative)?;
        if meta.is_dir() {
            tree.insert(format!("{key}/"), String::new());
            fingerprint_children(root, &entry.path(), false, tree)?;
        } else if meta.is_file() {
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if meta.nlink() != 1 {
                    return Err(io::Error::other("Unexpected hard link in world"));
                }
            }
            let mut file = open_file(&entry.path(), false)?;
            let mut hash = Sha256::new();
            io::copy(&mut file, &mut hash)?;
            tree.insert(key, format!("{}:{:x}", meta.len(), hash.finalize()));
        } else {
            return Err(io::Error::other("Unexpected special file in world"));
        }
    }
    Ok(())
}

fn clean_relative(path: &Path) -> io::Result<String> {
    if path
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err(io::Error::other("Invalid world entry"));
    }
    path.to_str()
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("Invalid world entry"))
}

fn directory(path: &Path) -> io::Result<()> {
    if !metadata(path)?.is_dir() {
        return Err(io::Error::other("Not a directory"));
    }
    Ok(())
}

fn exists(path: &Path) -> io::Result<bool> {
    match metadata(path) {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}

fn state_root(run: &Path) -> Result<PathBuf, String> {
    let state = run
        .parent()
        .ok_or("Invalid run game directory")?
        .to_path_buf();
    directory(&state).map_err(|e| e.to_string())?;
    Ok(state)
}

const METADATA_LIMIT: usize = 16 * 1024 * 1024;

fn load<T: for<'de> Deserialize<'de>>(path: &Path) -> io::Result<T> {
    let meta = metadata(path)?;
    if !meta.is_file() || meta.len() > METADATA_LIMIT as u64 {
        return Err(io::Error::other("Invalid projection metadata"));
    }
    serde_json::from_reader(open_file(path, false)?.take(meta.len().saturating_add(1)))
        .map_err(io::Error::other)
}

fn serialized(value: &impl Serialize) -> io::Result<Vec<u8>> {
    let bytes = serde_json::to_vec(value).map_err(io::Error::other)?;
    if bytes.len() > METADATA_LIMIT {
        return Err(io::Error::other("Projection metadata is too large"));
    }
    Ok(bytes)
}

fn store(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let bytes = serialized(value)?;
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Invalid projection metadata path"))?;
    directory(parent)?;
    let mut staged = NamedTempFile::new_in(parent)?;
    staged.write_all(&bytes)?;
    staged.as_file().sync_all()?;
    staged.persist(path).map_err(|e| e.error)?;
    Ok(())
}

#[cfg(test)]
mod tests;
