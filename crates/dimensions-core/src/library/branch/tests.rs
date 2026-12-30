use super::*;
use crate::{runtime, world_index, world_trust};
use std::sync::{Arc, Barrier};

fn setup() -> (tempfile::TempDir, Instance, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let source = super::super::create(
        &root.join("instances"),
        "Survival".into(),
        "26.3".into(),
        super::super::Loader::Vanilla,
    )
    .unwrap();
    let game = runtime::game_dir(root, &source.id).unwrap();
    for (path, body) in [
        ("mods/a.jar", "old"),
        ("mods/b.jar.disabled", "off"),
        ("options.txt", "music:off"),
        ("config/a.toml", "base"),
        ("resourcepacks/archive.zip", "pixels"),
        ("saves/River/level.dat", "world"),
        ("saves/Other/level.dat", "other"),
        ("launcher.log", "no"),
        ("launcher_accounts.json", "secret"),
    ] {
        let path = game.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    (temp, source, game)
}
fn request(root: &Path, source: &Instance) -> Request {
    let review = review(root, &source.id).unwrap();
    Request {
        operation_id: review.operation_id,
        source_id: source.id.clone(),
        confirmation: review.confirmation,
        name: "  Trial  ".into(),
        world_ids: vec![],
    }
}
#[test]
fn empty_review_is_read_only_and_settings_survive_parent_disappearance() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut source = super::super::create(
        &root.join("instances"),
        "Base".into(),
        "26.3".into(),
        super::super::Loader::Vanilla,
    )
    .unwrap();
    source.launch.width = 1120;
    super::super::save_launch(root, &source.id, source.launch).unwrap();
    super::super::set_game_navigation(root, &source.id, true, |_| true).unwrap();
    source.game_navigation = true;
    let req = request(root, &source);
    assert!(!root.join("games").exists());
    assert!(!root.join("storage.lock").exists());
    assert!(!root.join(STORE).exists());
    let child = create(root, req.clone()).unwrap();
    assert_eq!(child.launch, source.launch);
    assert!(!child.game_navigation);
    let manifest = fs::read(
        root.join(STORE)
            .join(&req.operation_id)
            .join("baseline.json"),
    )
    .unwrap();
    let value: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
    assert!(value.get("java").is_none() && value.get("launch").is_none());
    fs::remove_file(root.join("instances").join(format!("{}.json", source.id))).unwrap();
    assert!(source_of(root, &child.id).unwrap().is_none());
    assert_eq!(runtime::instance(root, &child.id).unwrap(), child);
    assert_eq!(create(root, req).unwrap().id, child.id);
}
#[test]
fn inherited_java_is_reviewed_and_private_properties_are_not_copied() {
    let (tmp, source, _) = setup();
    let root = tmp.path();
    let req = request(root, &source);
    let major = crate::manifest::java_major(&source.version).unwrap();
    let home = root.join("runtime-root");
    let bin = home.join("bin");
    fs::create_dir_all(&bin).unwrap();
    let executable = bin.join(if cfg!(windows) { "java.exe" } else { "java" });
    fs::write(&executable, b"").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o755)).unwrap();
    }
    fs::write(
        home.join("release"),
        format!(
            "JAVA_VERSION=\"{major}\"\nOS_NAME=\"{}\"\nOS_ARCH=\"{}\"\n",
            std::env::consts::OS,
            std::env::consts::ARCH
        ),
    )
    .unwrap();
    preferences::patch(
        root,
        preferences::Patch {
            java_runtimes: vec![preferences::JavaRuntimeSetting {
                major,
                path: home.to_str().unwrap().into(),
            }],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(create(root, req).unwrap_err(), CHANGED);
    let mut settings = source.java.clone();
    settings.args.push("-Dmod.name=normal value".into());
    super::super::save_java(root, &source.id, settings.clone()).unwrap();
    let reviewed = request(root, &source);
    let mut global = preferences::read_file(root).unwrap();
    global.java_runtimes.push(preferences::JavaRuntimeSetting {
        major: major + 1,
        path: root
            .join("unavailable-unrelated-java")
            .to_str()
            .unwrap()
            .into(),
    });
    fs::write(
        root.join("preferences.json"),
        serde_json::to_vec(&global).unwrap(),
    )
    .unwrap();
    let child = create(root, reviewed).unwrap();
    assert_eq!(child.java, settings);
    let baseline = fs::read_to_string(
        root.join(STORE)
            .join(&child.origin().unwrap().operation_id)
            .join("baseline.json"),
    )
    .unwrap();
    assert!(!baseline.contains("runtime-root") && !baseline.contains("normal value"));
    let stale = request(root, &source);
    let operation = stale.operation_id.clone();
    settings.args.push("-Dmod.accessToken=private-value".into());
    super::super::save_java(root, &source.id, settings).unwrap();
    let error = review(root, &source.id).err().unwrap();
    assert_eq!(create(root, stale).unwrap_err(), error);
    assert!(error.contains("JVM arguments"));
    for marker in [
        "private-value",
        "-Dmod",
        "accessToken",
        "runtime-root",
        root.to_str().unwrap(),
    ] {
        assert!(!error.contains(marker));
    }
    assert!(Reservation::open(root, &operation).unwrap().is_none());
    assert!(!root.join(STORE).join(operation).exists());
    assert_eq!(
        fs::read_dir(root.join(STORE).join("pending"))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(
        super::super::list(&root.join("instances")).unwrap().len(),
        2
    );
}
#[test]
fn moving_last_member_preserves_group_and_reviewed_environment() {
    let (tmp, source, _) = setup();
    let root = tmp.path();
    let instances = root.join("instances");
    let ids = std::slice::from_ref(&source.id);
    super::super::organize(root, ids, "Old").unwrap();
    let req = request(root, &source);
    super::super::edit_group(&instances, Some("Old".into()), Some("Named".into())).unwrap();
    super::super::organize(root, ids, "").unwrap();
    let child = create(root, req).unwrap();
    assert_eq!(super::super::groups(&instances).unwrap(), ["Named"]);
    assert_eq!(child.origin().unwrap().source_id, source.id);
    assert!(child.group.is_empty());
    assert!(diff::compare(root, &child.id).unwrap().mods.is_empty());
}
#[test]
fn lineage_uses_creation_baseline_not_live_parent_and_is_not_a_world_grant() {
    let (tmp, source, game) = setup();
    let root = tmp.path();
    let req = request(root, &source);
    let child = create(root, req).unwrap();
    assert_ne!(source.id, child.id);
    assert_eq!(child.name, "Trial");
    assert_eq!(child.last_played, 0);
    assert!(!child.pinned);
    assert!(child.last_target.is_none());
    let clone = runtime::game_dir(root, &child.id).unwrap();
    for name in [
        "saves",
        "launcher.log",
        "launcher_accounts.json",
        "runtime.lock",
        ".dimensions-run",
    ] {
        assert!(!clone.join(name).exists(), "{name}");
    }
    assert_eq!(fs::read(clone.join("mods/b.jar.disabled")).unwrap(), b"off");
    fs::write(clone.join("config/a.toml"), "changed").unwrap();
    assert_eq!(fs::read(game.join("config/a.toml")).unwrap(), b"base");
    fs::write(game.join("mods/a.jar"), "new").unwrap();
    assert_eq!(fs::read(clone.join("mods/a.jar")).unwrap(), b"old");
    let info = child.origin().unwrap();
    assert_eq!(info.source_name, "Survival");
    let baseline = read_baseline(root, info).unwrap();
    assert_eq!(
        baseline.environment.bytes(),
        b"oldoffmusic:offbasepixels".len() as u64
    );
    assert!(inputs::verify(&game, &baseline.environment).is_err());
    let grandchild = create(root, request(root, &child)).unwrap();
    assert_eq!(
        source_of(root, &grandchild.id).unwrap().unwrap().id,
        child.id
    );
    super::super::update(
        &root.join("instances"),
        &source.id,
        "Renamed".into(),
        2048,
        false,
        false,
    )
    .unwrap();
    assert_eq!(source_of(root, &child.id).unwrap().unwrap().name, "Renamed");
    super::super::batch_archive(
        &root.join("instances"),
        std::slice::from_ref(&source.id),
        true,
    )
    .unwrap();
    assert!(source_of(root, &child.id).unwrap().is_none());
    let _guard = runtime::instance_lock(root, &child.id).unwrap();
    let view =
        runtime::projection::prepare(root, &clone, &child, &Uuid::now_v7().to_string()).unwrap();
    assert!(view.view.join("mods/a.jar").exists());
    assert!(!view.view.join("saves/River").exists());
}
#[test]
fn only_selected_copies_are_playable_and_a_changed_selection_never_replays() {
    let (tmp, source, game) = setup();
    let root = tmp.path();
    let id = world_index::scan::world_id(&game.join("saves/River")).unwrap();
    let mut req = request(root, &source);
    req.world_ids = vec![id.clone(), id.clone()];
    let child = create(root, req.clone()).unwrap();
    let dest = runtime::game_dir(root, &child.id).unwrap();
    let path = dest.join("saves/River");
    let copy_id = world_index::scan::world_id(&path).unwrap();
    assert_ne!(copy_id, id);
    assert_eq!(fs::read_dir(dest.join("saves")).unwrap().count(), 1);
    let env = world_trust::environment(&dest, &child).unwrap();
    assert!(world_trust::permitted(root, &path, &env).unwrap());
    assert!(!world_trust::permitted(root, &game.join("saves/River"), &env).unwrap());
    assert_eq!(
        world_index::for_launch(root, &child, &copy_id).unwrap(),
        "River"
    );
    let launch =
        runtime::projection::prepare(root, &dest, &child, &Uuid::now_v7().to_string()).unwrap();
    assert_eq!(
        fs::read(launch.view.join("saves/River/level.dat")).unwrap(),
        b"world"
    );
    assert!(!launch.view.join("saves/Other").exists());
    fs::write(path.join("level.dat"), "new").unwrap();
    assert_eq!(
        fs::read(game.join("saves/River/level.dat")).unwrap(),
        b"world"
    );
    req.world_ids.pop();
    req.name = "Trial".into();
    assert_eq!(create(root, req.clone()).unwrap().id, child.id);
    for field in 0..3 {
        let mut changed = req.clone();
        match field {
            0 => changed.name = "Other".into(),
            1 => changed.world_ids.clear(),
            _ => changed.source_id = child.id.clone(),
        };
        assert!(create(root, changed).is_err());
    }
    assert_eq!(
        super::super::list(&root.join("instances")).unwrap().len(),
        2
    );
}
thread_local! {
    static FAULT: std::cell::Cell<Option<String>> = const {std::cell::Cell::new(None)};
}

pub(super) fn before_baseline(root: &Path) -> Result<(), String> {
    match FAULT.take() {
        None => Ok(()),
        Some(id) if id.is_empty() => Err(message(io::ErrorKind::StorageFull.into())),
        Some(id) => {
            assert!(operation::cancel(root, &id));
            Ok(())
        }
    }
}

#[test]
fn interrupted_staging_is_unpublished_and_the_same_intent_can_retry() {
    for cancel in [false, true] {
        let (tmp, source, game) = setup();
        let root = tmp.path();
        let mut req = request(root, &source);
        req.world_ids
            .push(world_index::scan::world_id(&game.join("saves/River")).unwrap());
        let job = operation::Operation::begin(root, "branch");
        FAULT.set(Some(if cancel {
            job.id().into()
        } else {
            String::new()
        }));
        let err = job.run(|| create(root, req.clone())).unwrap_err();
        if cancel {
            assert_eq!(job.failure(err).category, "cancelled");
        } else {
            assert_eq!(err, message(io::ErrorKind::StorageFull.into()));
        }
        drop(job);
        let tx = Reservation::open(root, &req.operation_id).unwrap().unwrap();
        assert!(!tx.pending(root).exists());
        assert_eq!(fs::read_dir(root.join("games")).unwrap().count(), 1);
        assert_eq!(
            fs::read(game.join("saves/River/level.dat")).unwrap(),
            b"world"
        );
        assert_eq!(
            super::super::list(&root.join("instances")).unwrap().len(),
            1
        );
        let mut altered = req.clone();
        altered.world_ids.clear();
        assert_eq!(create(root, altered).unwrap_err(), MISMATCH);
        assert_eq!(create(root, req).unwrap().id, tx.target);
    }
}

#[test]
fn stale_modified_unsafe_or_live_sources_never_publish() {
    let (tmp, source, game) = setup();
    let root = tmp.path();
    let req = request(root, &source);
    let lock = runtime::instance_lock(root, &source.id).unwrap();
    assert!(review(root, &source.id).is_err());
    assert!(create(root, req.clone()).is_err());
    drop(lock);
    fs::write(game.join("mods/a.jar"), b"new").unwrap();
    assert!(create(root, req).is_err());
    let req = request(root, &source);
    fs::write(game.join("saves/River/level.dat"), b"later").unwrap();
    assert!(create(root, req).is_err());
    let req = request(root, &source);
    fs::hard_link(game.join("mods/a.jar"), root.join("other.jar")).unwrap();
    assert!(create(root, req).is_err());
    assert_eq!(fs::read(root.join("other.jar")).unwrap(), b"new");
    assert_eq!(
        super::super::list(&root.join("instances")).unwrap().len(),
        1
    );
}
#[test]
fn concurrent_confirmation_returns_one_child_and_never_resurrects_it() {
    let (tmp, source, _) = setup();
    let root = tmp.path();
    let req = request(root, &source);
    let barrier = Arc::new(Barrier::new(2));
    let created = std::thread::scope(|s| {
        let jobs = [0, 1].map(|_| {
            let barrier = barrier.clone();
            let req = req.clone();
            s.spawn(move || {
                barrier.wait();
                create(root, req).unwrap().id
            })
        });
        jobs.map(|job| job.join().unwrap())
    });
    assert_eq!(created[0], created[1]);
    let dir = root.join("instances");
    assert_eq!(super::super::list(&dir).unwrap().len(), 2);
    super::super::batch_archive(&dir, std::slice::from_ref(&source.id), true).unwrap();
    assert_eq!(create(root, req.clone()).unwrap().id, created[0]);
    fs::remove_file(dir.join(format!("{}.json", created[0]))).unwrap();
    assert!(create(root, req).is_err());
    assert_eq!(super::super::list(&dir).unwrap().len(), 1);
}
#[test]
fn interrupted_publish_reopens_twice_without_an_extra_child() {
    const VAR: &str = "DIMENSIONS_BRANCH_CHECKPOINT";
    if let Ok(path) = std::env::var("DIMENSIONS_BRANCH_TEST_ROOT") {
        let root = Path::new(&path);
        let req: Request = serde_json::from_slice(&fs::read(root.join("review")).unwrap()).unwrap();
        let _ = create(root, req);
        panic!("did not interrupt");
    }
    for point in ["prepared", "directory", "before-record", "after-record"] {
        let (tmp, source, game) = setup();
        let root = tmp.path();
        let mut req = request(root, &source);
        req.world_ids
            .push(world_index::scan::world_id(&game.join("saves/River")).unwrap());
        fs::write(root.join("review"), serde_json::to_vec(&req).unwrap()).unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "library::branch::tests::interrupted_publish_reopens_twice_without_an_extra_child",
            ])
            .env("DIMENSIONS_BRANCH_TEST_ROOT", root)
            .env(VAR, point)
            .status()
            .unwrap();
        assert_eq!(status.code(), Some(77), "{point}");
        let records = root.join("instances");
        let published = point == "after-record";
        let tx = Reservation::open(root, &req.operation_id).unwrap().unwrap();
        assert_eq!(
            records.join(format!("{}.json", tx.target)).is_file(),
            published
        );
        assert_eq!(super::super::list(&records).unwrap().len(), 1);
        assert!(runtime::instance_lock(root, &tx.target).is_err());
        assert!(
            super::super::update(&records, &tx.target, "Hijack".into(), 2048, false, true).is_err()
        );
        if published {
            let child_path = records.join(format!("{}.json", tx.target));
            let original = fs::read(&child_path).unwrap();
            let pending_error = "Finish branch recovery before using this instance";
            assert_eq!(
                super::super::update(&records, &tx.target, "Blocked".into(), 2048, true, false)
                    .unwrap_err(),
                pending_error
            );
            assert_eq!(
                super::super::batch_archive(&records, std::slice::from_ref(&tx.target), true)
                    .unwrap_err(),
                pending_error
            );
            assert_eq!(
                crate::removal::preview(root, &tx.target, None)
                    .err()
                    .unwrap(),
                pending_error
            );
            assert_eq!(
                crate::removal::confirm(root, &tx.target, None, "", &[])
                    .err()
                    .unwrap(),
                pending_error
            );
            assert_eq!(fs::read(&child_path).unwrap(), original);
            let mut altered: Instance = serde_json::from_slice(&original).unwrap();
            altered.name = "Changed before receipt".into();
            fs::write(&child_path, serialize(&altered).unwrap()).unwrap();
            assert!(recover(root).is_err());
            assert!(runtime::instance_lock(root, &tx.target).is_err());
            altered.branch = None;
            fs::write(&child_path, serialize(&altered).unwrap()).unwrap();
            assert!(recover(root).is_err());
            assert_eq!(super::super::list(&records).unwrap().len(), 1);
            assert!(runtime::instance_lock(root, &tx.target).is_err());
            assert_eq!(
                super::super::update(&records, &tx.target, "Blocked".into(), 2048, false, false)
                    .unwrap_err(),
                pending_error
            );
            fs::write(&child_path, original).unwrap();
            let dest = game.parent().unwrap().join(&tx.target);
            let copy = dest.join("saves/River");
            let data = copy.join("level.dat");
            let moved = root.join("real-level");
            fs::rename(&data, &moved).unwrap();
            fs::write(&data, b"world").unwrap();
            assert!(recover(root).is_err());
            assert!(
                !world_trust::permitted(
                    root,
                    &copy,
                    &world_trust::environment(&dest, &source).unwrap()
                )
                .unwrap()
            );
            assert!(runtime::instance_lock(root, &tx.target).is_err());
            fs::remove_file(&data).unwrap();
            fs::rename(&moved, &data).unwrap();
        }
        if published {
            super::super::batch_archive(&records, std::slice::from_ref(&source.id), true).unwrap();
        }
        let pending = root.join(STORE).join("pending");
        let bad = if published {
            pending.join("zzz")
        } else {
            pending.join("000-invalid")
        };
        fs::create_dir(&bad).unwrap();
        fs::write(bad.join("keep"), b"unrelated").unwrap();
        for _ in 0..2 {
            let reason = recover(root).unwrap_err();
            assert!(reason.contains(bad.file_name().unwrap().to_str().unwrap()));
            assert_eq!(fs::read(bad.join("keep")).unwrap(), b"unrelated");
            assert_eq!(super::super::list(&records).unwrap().len(), 2);
        }
        let a = create(root, req.clone()).unwrap();
        assert!(
            world_index::for_launch(
                root,
                &a,
                &world_index::scan::world_id(&root.join("games").join(&a.id).join("saves/River"))
                    .unwrap()
            )
            .is_ok()
        );
        let b = create(root, req).unwrap();
        assert_eq!(a, b);
        assert_eq!(super::super::list(&records).unwrap().len(), 2);
        assert_eq!(fs::read_dir(root.join("games")).unwrap().count(), 2);
        assert_eq!(
            fs::read(game.join("saves/River/level.dat")).unwrap(),
            b"world"
        );
    }
}
