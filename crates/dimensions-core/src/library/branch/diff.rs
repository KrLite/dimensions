use super::super::Loader;
use crate::{
    migration::{self, branch_inputs as inputs},
    mod_queue, preferences, runtime, swap,
};
use serde::{Deserialize, Serialize};
use std::{cmp::Ordering, collections::BTreeMap, path::Path};

const INVALID: &str = "Cannot verify the branch baseline";
const CHANGED: &str = "The branch changed while its differences were being read";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comparison {
    pub version_before: String,
    pub version_now: String,
    pub loader_before: Loader,
    pub loader_now: Loader,
    pub pending: bool,
    pub mods: Vec<Change>,
    pub configs: Vec<Change>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Change {
    pub path: String,
    pub kind: Kind,
    pub before_enabled: Option<bool>,
    pub after_enabled: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Added,
    Removed,
    Changed,
    Enabled,
    Disabled,
}

#[derive(Clone, Copy)]
struct State<'a> {
    digest: &'a str,
    enabled: Option<bool>,
}

/// Compares an ordinary branch with its immutable creation baseline.
///
/// The live child directory is the only current environment read. A pending
/// Mod queue is reported, but its staged desired tree is never used as current
/// state and no recovery, cleanup, or launch side effect is performed.
pub fn compare(root: &Path, id: &str) -> Result<Comparison, String> {
    let storage = preferences::existing_storage(root)?;
    let had_storage_lock = storage.is_some();
    let row = runtime::instance(root, id)?;
    let origin = row.origin().ok_or_else(|| INVALID.to_string())?;
    let baseline = super::read_baseline(root, origin)?;
    if baseline.target != id {
        return Err(INVALID.into());
    }

    let games = preferences::games_path_read_only(root).map_err(|error| error.to_string())?;
    let game = games.join(id);
    let binding = swap::instance_binding(&game).map_err(|_| INVALID.to_string())?;
    let guard = migration::GameGuard::existing(root, &games, id)?;
    let pending = pending_state(&game)?;
    let current = inputs::scan(&game)?;

    let (baseline_mods, baseline_configs) = maps(&baseline.environment)?;
    let (current_mods, current_configs) = maps(&current)?;
    let mods = changes(baseline_mods, current_mods);
    let configs = changes(baseline_configs, current_configs);

    guard.verify().map_err(|_| CHANGED.to_string())?;
    if pending_state(&game)? != pending
        || preferences::games_path_read_only(root).map_err(|error| error.to_string())? != games
        || swap::instance_binding(&game).map_err(|_| CHANGED.to_string())? != binding
        || runtime::instance(root, id)? != row
        || preferences::existing_storage(root)?.is_some() != had_storage_lock
    {
        return Err(CHANGED.into());
    }

    Ok(Comparison {
        version_before: baseline.game_version,
        version_now: row.version,
        loader_before: baseline.loader,
        loader_now: row.loader,
        pending,
        mods,
        configs,
    })
}

fn pending_state(game: &Path) -> Result<bool, String> {
    let pending = mod_queue::has_pending(game)?;
    for path in [
        game.join(".dimensions-mod-queue-retire.json"),
        game.join(".dimensions-mod-queue/plan/apply.json"),
    ] {
        match preferences::checked_metadata(&path) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.to_string()),
            Ok(_) => return Err("Finish Mod recovery before comparing this branch".into()),
        }
    }
    Ok(pending)
}

type Entries<'a> = BTreeMap<&'a str, State<'a>>;

fn maps(manifest: &inputs::Manifest) -> Result<(Entries<'_>, Entries<'_>), String> {
    let mut mods = BTreeMap::new();
    let mut configs = BTreeMap::new();
    for entry in manifest.comparison_entries()? {
        let map = match entry.class {
            inputs::ComparisonClass::Mod => &mut mods,
            inputs::ComparisonClass::Config => &mut configs,
        };
        if map
            .insert(
                entry.path,
                State {
                    digest: entry.sha256,
                    enabled: entry.enabled,
                },
            )
            .is_some()
        {
            return Err(format!("Ambiguous branch entry: {}", entry.path));
        }
    }
    Ok((mods, configs))
}

fn changes(before: Entries<'_>, after: Entries<'_>) -> Vec<Change> {
    let mut before = before.into_iter().peekable();
    let mut after = after.into_iter().peekable();
    let mut result = Vec::new();
    loop {
        match (before.peek(), after.peek()) {
            (Some((left, _)), Some((right, _))) => match left.cmp(right) {
                Ordering::Less => {
                    let (path, state) = before.next().unwrap();
                    result.push(removed(path, state));
                }
                Ordering::Greater => {
                    let (path, state) = after.next().unwrap();
                    result.push(added(path, state));
                }
                Ordering::Equal => {
                    let (path, old) = before.next().unwrap();
                    let (_, new) = after.next().unwrap();
                    if let Some(change) = changed(path, old, new) {
                        result.push(change);
                    }
                }
            },
            (Some(_), None) => {
                let (path, state) = before.next().unwrap();
                result.push(removed(path, state));
            }
            (None, Some(_)) => {
                let (path, state) = after.next().unwrap();
                result.push(added(path, state));
            }
            (None, None) => return result,
        }
    }
}

fn added(path: &str, state: State<'_>) -> Change {
    Change {
        path: path.into(),
        kind: Kind::Added,
        before_enabled: None,
        after_enabled: state.enabled,
    }
}

fn removed(path: &str, state: State<'_>) -> Change {
    Change {
        path: path.into(),
        kind: Kind::Removed,
        before_enabled: state.enabled,
        after_enabled: None,
    }
}

fn changed(path: &str, before: State<'_>, after: State<'_>) -> Option<Change> {
    if before.digest != after.digest {
        return Some(Change {
            path: path.into(),
            kind: Kind::Changed,
            before_enabled: before.enabled,
            after_enabled: after.enabled,
        });
    }
    if before.enabled == after.enabled {
        return None;
    }
    Some(Change {
        path: path.into(),
        kind: if after.enabled == Some(true) {
            Kind::Enabled
        } else {
            Kind::Disabled
        },
        before_enabled: before.enabled,
        after_enabled: after.enabled,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::{self, Instance, branch};
    use std::{fs, path::PathBuf};

    fn fixture() -> (tempfile::TempDir, Instance, Instance, PathBuf, PathBuf) {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let source = library::create(
            &root.join("instances"),
            "Base".into(),
            "1.21.4".into(),
            Loader::Fabric("0.16.9".into()),
        )
        .unwrap();
        let source_game = runtime::game_dir(root, &source.id).unwrap();
        for (path, bytes) in [
            ("mods/a.jar", b"old".as_slice()),
            ("mods/b.jar.disabled", b"same".as_slice()),
            ("mods/nested/c.JAR", b"nested".as_slice()),
            ("config/a.toml", b"base".as_slice()),
            ("options.txt", b"music:false".as_slice()),
            ("resourcepacks/art.zip", b"pixels".as_slice()),
        ] {
            let path = source_game.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, bytes).unwrap();
        }
        let review = branch::review(root, &source.id).unwrap();
        let child = branch::create(
            root,
            branch::Request {
                source_id: source.id.clone(),
                operation_id: review.operation_id,
                confirmation: review.confirmation,
                name: "Trial".into(),
                world_ids: Vec::new(),
            },
        )
        .unwrap();
        let child_game = source_game.parent().unwrap().join(&child.id);
        (temp, source, child, source_game, child_game)
    }

    fn replace_baseline(
        root: &Path,
        child: &Instance,
        edit: impl FnOnce(&mut super::super::Baseline),
    ) {
        let origin = child.origin().unwrap();
        let mut baseline = super::super::read_baseline(root, origin).unwrap();
        edit(&mut baseline);
        let bytes = serde_json::to_vec(&baseline).unwrap();
        let path = root
            .join(super::super::STORE)
            .join(&origin.operation_id)
            .join("baseline.json");
        fs::write(path, &bytes).unwrap();
        let digest = super::super::hash(&bytes);
        library::change(&root.join("instances"), &child.id, |record| {
            let Some(branch::Link::Current(origin)) = &mut record.instance.branch else {
                panic!("fixture lost its branch origin");
            };
            origin.baseline = digest;
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn immutable_baseline_survives_parent_mutation_archive_and_removal() {
        let (temp, source, child, source_game, _child_game) = fixture();
        let root = temp.path();
        let initial = compare(root, &child.id).unwrap();
        assert!(initial.mods.is_empty() && initial.configs.is_empty() && !initial.pending);
        assert_eq!(initial.version_before, "1.21.4");
        assert_eq!(initial.version_now, "1.21.4");
        assert_eq!(initial.loader_before, Loader::Fabric("0.16.9".into()));
        assert_eq!(initial.loader_now, initial.loader_before);

        fs::write(source_game.join("mods/a.jar"), b"parent changed").unwrap();
        fs::write(source_game.join("config/a.toml"), b"parent changed").unwrap();
        library::batch_archive(
            &root.join("instances"),
            std::slice::from_ref(&source.id),
            true,
        )
        .unwrap();
        assert!(compare(root, &child.id).unwrap().mods.is_empty());

        fs::remove_file(root.join("instances").join(format!("{}.json", source.id))).unwrap();
        fs::remove_dir_all(source_game).unwrap();
        let after_removal = compare(root, &child.id).unwrap();
        assert!(after_removal.mods.is_empty() && after_removal.configs.is_empty());
    }

    #[test]
    fn reports_replacement_toggle_nested_mods_and_only_configuration_paths() {
        let (temp, _source, child, _source_game, game) = fixture();
        let root = temp.path();
        fs::rename(game.join("mods/a.jar"), game.join("mods/a.jar.disabled")).unwrap();
        fs::write(game.join("mods/a.jar.disabled"), b"replacement").unwrap();
        fs::rename(game.join("mods/b.jar.disabled"), game.join("mods/b.jar")).unwrap();
        fs::write(game.join("mods/nested/c.JAR"), b"nested replacement").unwrap();
        fs::write(game.join("mods/Z.JAR.DISABLED"), b"upper").unwrap();
        fs::write(game.join("config/a.toml"), b"changed").unwrap();
        fs::remove_file(game.join("options.txt")).unwrap();
        fs::create_dir(game.join("scripts")).unwrap();
        fs::write(game.join("scripts/new.js"), b"script body").unwrap();
        fs::write(game.join("resourcepacks/art.zip"), b"ignored replacement").unwrap();
        fs::write(game.join("config/access_token.txt"), b"not exposed").unwrap();

        let result = compare(root, &child.id).unwrap();
        assert_eq!(
            result.mods,
            vec![
                Change {
                    path: "mods/Z.JAR".into(),
                    kind: Kind::Added,
                    before_enabled: None,
                    after_enabled: Some(false),
                },
                Change {
                    path: "mods/a.jar".into(),
                    kind: Kind::Changed,
                    before_enabled: Some(true),
                    after_enabled: Some(false),
                },
                Change {
                    path: "mods/b.jar".into(),
                    kind: Kind::Enabled,
                    before_enabled: Some(false),
                    after_enabled: Some(true),
                },
                Change {
                    path: "mods/nested/c.JAR".into(),
                    kind: Kind::Changed,
                    before_enabled: Some(true),
                    after_enabled: Some(true),
                },
            ]
        );
        assert_eq!(
            result.configs,
            vec![
                Change {
                    path: "config/a.toml".into(),
                    kind: Kind::Changed,
                    before_enabled: None,
                    after_enabled: None,
                },
                Change {
                    path: "options.txt".into(),
                    kind: Kind::Removed,
                    before_enabled: None,
                    after_enabled: None,
                },
                Change {
                    path: "scripts/new.js".into(),
                    kind: Kind::Added,
                    before_enabled: None,
                    after_enabled: None,
                },
            ]
        );
    }

    #[test]
    fn live_state_is_explicit_while_an_ordinary_queue_is_pending() {
        let (temp, _source, child, _source_game, game) = fixture();
        mod_queue::edit_checked(
            &game,
            || Ok(()),
            |staged| {
                fs::write(staged.join("mods/a.jar"), b"queued replacement")
                    .map_err(|error| error.to_string())
            },
        )
        .unwrap();
        let result = compare(temp.path(), &child.id).unwrap();
        assert!(result.pending);
        assert!(result.mods.is_empty());

        fs::write(
            game.join(".dimensions-mod-queue/plan/apply.json"),
            b"interrupted",
        )
        .unwrap();
        assert!(compare(temp.path(), &child.id).is_err());
    }

    #[test]
    fn collisions_and_unavailable_or_invalid_baselines_fail_closed() {
        let (temp, _source, child, _source_game, game) = fixture();
        let root = temp.path();
        fs::copy(game.join("mods/a.jar"), game.join("mods/a.jar.disabled")).unwrap();
        assert!(compare(root, &child.id).unwrap_err().contains("Ambiguous"));
        fs::remove_file(game.join("mods/a.jar.disabled")).unwrap();

        let origin = child.origin().unwrap();
        let baseline = root
            .join(super::super::STORE)
            .join(&origin.operation_id)
            .join("baseline.json");
        fs::remove_file(&baseline).unwrap();
        assert!(compare(root, &child.id).is_err());
        fs::write(&baseline, b"{}").unwrap();
        assert!(compare(root, &child.id).is_err());
    }

    #[test]
    fn unknown_baseline_versions_and_wrong_targets_fail_closed() {
        let (temp, _source, child, _source_game, _game) = fixture();
        replace_baseline(temp.path(), &child, |baseline| baseline.version += 1);
        assert!(compare(temp.path(), &child.id).is_err());

        let (temp, _source, child, _source_game, _game) = fixture();
        replace_baseline(temp.path(), &child, |baseline| {
            baseline.target = uuid::Uuid::now_v7().to_string();
        });
        assert!(compare(temp.path(), &child.id).is_err());
    }

    #[test]
    fn live_projection_and_damaged_target_never_look_unchanged() {
        let (temp, _source, child, _source_game, game) = fixture();
        let root = temp.path();
        fs::write(game.join(".dimensions-active-run.json"), b"{}").unwrap();
        assert!(compare(root, &child.id).is_err());
        fs::remove_file(game.join(".dimensions-active-run.json")).unwrap();

        fs::remove_dir_all(&game).unwrap();
        assert!(compare(root, &child.id).is_err());
    }
}
