use super::*;
use std::fs;

fn world(root: &Path, name: &str, value: &str) -> PathBuf {
    let path = root.join("saves").join(name);
    fs::create_dir_all(&path).unwrap();
    fs::write(path.join("level.dat"), value).unwrap();
    fs::write(path.join("data.txt"), value).unwrap();
    path
}

#[test]
fn zero_one_and_multiple_worlds_prepare_without_linking_sources() {
    for count in 0..=3 {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("game");
        let run = game.join(".dimensions-run/a/game");
        fs::create_dir_all(run.join("saves")).unwrap();
        let mut allowed = Vec::new();
        for index in 0..count {
            let folder = format!("World{index}");
            world(&game, &folder, "original");
            allowed.push(folder);
        }
        prepare(&game, &run, &allowed).unwrap();
        for folder in allowed {
            let source = game.join("saves").join(&folder);
            let projected = run.join("saves").join(&folder);
            assert_ne!(world_id(&source).unwrap(), world_id(&projected).unwrap());
            fs::write(projected.join("data.txt"), "run").unwrap();
            assert_eq!(
                fs::read_to_string(source.join("data.txt")).unwrap(),
                "original"
            );
        }
    }
}

#[test]
fn changed_projection_writes_back_without_replacing_world_identity() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("game");
    let run = game.join(".dimensions-run/a/game");
    fs::create_dir_all(run.join("saves")).unwrap();
    let source = world(&game, "Valley", "original");
    let identity = world_id(&source).unwrap();
    prepare(&game, &run, &["Valley".into()]).unwrap();
    fs::write(run.join("saves/Valley/data.txt"), "played").unwrap();
    let published = merge(&game, &run, false).unwrap();
    assert_eq!(published[0].status, Status::Updated);
    assert_eq!(published[0].original_id.as_deref(), Some(identity.as_str()));
    assert_eq!(world_id(&source).unwrap(), identity);
    assert_eq!(
        fs::read_to_string(source.join("data.txt")).unwrap(),
        "played"
    );
    assert!(verified(&game, &run, &published[0]).unwrap());
    assert_eq!(verified_many(&game, &run, &published).unwrap(), vec![true]);
    assert_eq!(merge(&game, &run, false).unwrap(), published);
    fs::write(source.join("data.txt"), "external after merge").unwrap();
    assert!(!verified(&game, &run, &published[0]).unwrap());
}

#[test]
fn changed_original_or_recreated_projection_is_published_independently() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("game");
    let run = game.join(".dimensions-run/a/game");
    fs::create_dir_all(run.join("saves")).unwrap();
    let source = world(&game, "Valley", "original");
    prepare(&game, &run, &["Valley".into()]).unwrap();
    fs::write(source.join("data.txt"), "external").unwrap();
    fs::write(run.join("saves/Valley/data.txt"), "played").unwrap();
    let published = merge(&game, &run, false).unwrap();
    assert_eq!(published[0].status, Status::Conflict);
    assert_eq!(
        fs::read_to_string(source.join("data.txt")).unwrap(),
        "external"
    );
    assert_ne!(published[0].folder, "Valley");
    assert_ne!(published[0].published_id, published[0].original_id);
    assert!(verified(&game, &run, &published[0]).unwrap());
    fs::write(
        game.join("saves")
            .join(&published[0].folder)
            .join("data.txt"),
        "replaced",
    )
    .unwrap();
    assert!(!verified(&game, &run, &published[0]).unwrap());
}

#[test]
fn missing_projection_archives_only_after_normal_exit_evidence() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("game");
    let run = game.join(".dimensions-run/a/game");
    fs::create_dir_all(run.join("saves")).unwrap();
    let source = world(&game, "Valley", "original");
    let identity = world_id(&source).unwrap();
    prepare(&game, &run, &["Valley".into()]).unwrap();
    fs::remove_dir_all(run.join("saves/Valley")).unwrap();

    let preserved = merge(&game, &run, false).unwrap();
    assert_eq!(preserved[0].status, Status::Conflict);
    assert!(source.exists());

    let run = game.join(".dimensions-run/b/game");
    fs::create_dir_all(run.join("saves")).unwrap();
    prepare(&game, &run, &["Valley".into()]).unwrap();
    fs::remove_dir_all(run.join("saves/Valley")).unwrap();
    let archived = merge(&game, &run, true).unwrap();
    assert_eq!(archived[0].status, Status::Archived);
    assert!(!source.exists());
    assert_eq!(
        world_id(&game.join("backups").join(&archived[0].folder)).unwrap(),
        identity
    );
    assert!(!verified(&game, &run, &archived[0]).unwrap());
}

#[test]
fn interrupted_writeback_replays_and_rejects_missing_or_colliding_stage() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("game");
    let run = game.join(".dimensions-run/a/game");
    fs::create_dir_all(run.join("saves")).unwrap();
    let original = world(&game, "Valley", "old");
    prepare(&game, &run, &["Valley".into()]).unwrap();
    let projected = run.join("saves/Valley");
    fs::write(projected.join("data.txt"), "new").unwrap();
    let state = run.parent().unwrap();
    let stage = state.join("injected-stage");
    copy_tree(&projected, &stage).unwrap();
    let archive = state.join("physical/injected");
    fs::create_dir_all(&archive).unwrap();
    let mut intent = Intent {
        folder: "Valley".into(),
        original_id: world_id(&original).unwrap(),
        projected_id: world_id(&projected).unwrap(),
        original_level_id: level_identity(&original).unwrap(),
        target_level_id: level_identity(&stage).unwrap(),
        stage_id: world_id(&stage).unwrap(),
        stage: "injected-stage".into(),
        archive: "physical/injected".into(),
        original: fingerprint(&original).unwrap(),
        target: fingerprint(&projected).unwrap(),
        phase: IntentPhase::Evacuate,
    };
    // Inject a mid-Evacuate interruption.
    move_new(&original.join("data.txt"), &archive.join("data.txt")).unwrap();
    complete_intent(&original, state, &mut intent).unwrap();
    assert_eq!(fingerprint(&original).unwrap(), intent.target);

    let mut missing = intent;
    missing.stage = "missing-stage".into();
    missing.target = Tree(BTreeMap::new());
    assert!(complete_intent(&original, state, &mut missing).is_err());

    let collision_stage = state.join("collision-stage");
    fs::create_dir(&collision_stage).unwrap();
    fs::write(collision_stage.join("external.txt"), "projected").unwrap();
    fs::write(original.join("external.txt"), "external").unwrap();
    let mut collision = Intent {
        folder: "Valley".into(),
        original_id: world_id(&original).unwrap(),
        projected_id: world_id(&projected).unwrap(),
        original_level_id: level_identity(&archive).unwrap(),
        target_level_id: level_identity(&original).unwrap(),
        stage_id: world_id(&collision_stage).unwrap(),
        stage: "collision-stage".into(),
        archive: "physical/injected".into(),
        original: fingerprint(&original).unwrap(),
        target: fingerprint(&projected).unwrap(),
        phase: IntentPhase::Install,
    };
    assert!(complete_intent(&original, state, &mut collision).is_err());
    assert_eq!(
        fs::read_to_string(original.join("external.txt")).unwrap(),
        "external"
    );
}

#[test]
fn receipts_reject_level_replacement_busy_locks_and_hardlinks() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("game");
    let run = game.join(".dimensions-run/a/game");
    fs::create_dir_all(run.join("saves")).unwrap();
    let source = world(&game, "Valley", "old");
    prepare(&game, &run, &["Valley".into()]).unwrap();
    fs::write(run.join("saves/Valley/data.txt"), "new").unwrap();
    let published = merge(&game, &run, false).unwrap();
    assert!(verified(&game, &run, &published[0]).unwrap());
    let level = source.join("level.dat");
    let bytes = fs::read(&level).unwrap();
    fs::remove_file(&level).unwrap();
    fs::write(&level, bytes).unwrap();
    assert!(!verified(&game, &run, &published[0]).unwrap());

    let busy = world(&game, "Busy", "busy");
    fs::write(busy.join("session.lock"), "lock").unwrap();
    let _guard = lock_session(&busy.join("session.lock")).unwrap();
    let run2 = game.join(".dimensions-run/b/game");
    fs::create_dir_all(run2.join("saves")).unwrap();
    assert!(prepare(&game, &run2, &["Busy".into()]).is_err());

    let linked = world(&game, "Linked", "linked");
    fs::hard_link(linked.join("data.txt"), linked.join("alias.txt")).unwrap();
    let run3 = game.join(".dimensions-run/c/game");
    fs::create_dir_all(run3.join("saves")).unwrap();
    assert!(prepare(&game, &run3, &["Linked".into()]).is_err());

    let input = game.join("copy-input");
    let occupied = game.join("copy-output");
    fs::write(&input, "source").unwrap();
    fs::write(&occupied, "external").unwrap();
    assert!(copy_file(&input, &occupied, 6).is_err());
    assert_eq!(fs::read_to_string(occupied).unwrap(), "external");
}

#[test]
fn publication_intents_survive_receipt_interruption_without_duplicates() {
    // New world.
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("game");
    let run = game.join(".dimensions-run/new/game");
    fs::create_dir_all(game.join("saves")).unwrap();
    fs::create_dir_all(run.join("saves")).unwrap();
    prepare(&game, &run, &[]).unwrap();
    let fresh = world(&run, "Fresh", "new");
    let fresh_id = world_id(&fresh).unwrap();
    publish_independent(
        &game,
        run.parent().unwrap(),
        &fresh,
        Publication {
            key: format!("new:{fresh_id}"),
            preferred: "Fresh".into(),
            projected_id: fresh_id,
            original_id: None,
            status: Status::New,
        },
    )
    .unwrap();
    let first = merge(&game, &run, false).unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(merge(&game, &run, false).unwrap(), first);
    assert_eq!(merge(&game, &run, false).unwrap(), first);

    // Conflict publication.
    let run = game.join(".dimensions-run/conflict/game");
    fs::create_dir_all(run.join("saves")).unwrap();
    let original = world(&game, "Valley", "old");
    prepare(&game, &run, &["Valley".into()]).unwrap();
    fs::write(original.join("data.txt"), "external").unwrap();
    let projected = run.join("saves/Valley");
    fs::write(projected.join("data.txt"), "played").unwrap();
    let projected_id = world_id(&projected).unwrap();
    publish_independent(
        &game,
        run.parent().unwrap(),
        &projected,
        Publication {
            key: "Valley".into(),
            preferred: "Valley".into(),
            projected_id,
            original_id: Some(world_id(&original).unwrap()),
            status: Status::Conflict,
        },
    )
    .unwrap();
    let first = merge(&game, &run, false).unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(merge(&game, &run, false).unwrap(), first);
    assert_eq!(merge(&game, &run, false).unwrap(), first);

    // Archive publication.
    let run = game.join(".dimensions-run/archive/game");
    fs::create_dir_all(run.join("saves")).unwrap();
    let archived_source = world(&game, "Mesa", "old");
    prepare(&game, &run, &["Mesa".into()]).unwrap();
    fs::remove_dir_all(run.join("saves/Mesa")).unwrap();
    let manifest: Manifest = load(&run.parent().unwrap().join(MANIFEST)).unwrap();
    archive_world(
        &game,
        run.parent().unwrap(),
        &archived_source,
        "Mesa",
        &manifest.worlds[0],
    )
    .unwrap();
    let first = merge(&game, &run, true).unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(merge(&game, &run, true).unwrap(), first);
    assert_eq!(merge(&game, &run, true).unwrap(), first);
}

#[test]
fn recovery_rejects_same_name_replacements_and_tampered_stages() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("game");
    let run = game.join(".dimensions-run/a/game");
    fs::create_dir_all(run.join("saves")).unwrap();
    let original = world(&game, "Valley", "old");
    prepare(&game, &run, &["Valley".into()]).unwrap();
    let projected = run.join("saves/Valley");
    fs::write(projected.join("data.txt"), "played").unwrap();
    let state = run.parent().unwrap();

    let stage = state.join("projection-stage-injected");
    copy_tree(&projected, &stage).unwrap();
    let archive = state.join(format!(
        "physical/{}-injected",
        world_id(&original).unwrap()
    ));
    fs::create_dir_all(&archive).unwrap();
    let mut intent = Intent {
        folder: "Valley".into(),
        original_id: world_id(&original).unwrap(),
        projected_id: world_id(&projected).unwrap(),
        original_level_id: level_identity(&original).unwrap(),
        target_level_id: level_identity(&stage).unwrap(),
        stage_id: world_id(&stage).unwrap(),
        stage: "projection-stage-injected".into(),
        archive: format!("physical/{}-injected", world_id(&original).unwrap()),
        original: fingerprint(&original).unwrap(),
        target: fingerprint(&stage).unwrap(),
        phase: IntentPhase::Evacuate,
    };
    fs::write(original.join("data.txt"), "external same name").unwrap();
    assert!(complete_intent(&original, state, &mut intent).is_err());
    assert_eq!(
        fs::read_to_string(original.join("data.txt")).unwrap(),
        "external same name"
    );

    // Restore the reviewed original and then mutate the private stage.
    fs::write(original.join("data.txt"), "old").unwrap();
    fs::write(stage.join("data.txt"), "tampered").unwrap();
    assert!(complete_intent(&original, state, &mut intent).is_err());
    fs::write(stage.join("data.txt"), "played").unwrap();
    fs::hard_link(stage.join("data.txt"), stage.join("alias.txt")).unwrap();
    assert!(complete_intent(&original, state, &mut intent).is_err());

    // Publication recovery binds both the stage directory and level.dat identities.
    let publish_stage = state.join("projection-publish-injected");
    copy_tree(&projected, &publish_stage).unwrap();
    let publish = PublishIntent {
        request: Publication {
            key: "Valley".into(),
            preferred: "Valley".into(),
            projected_id: world_id(&projected).unwrap(),
            original_id: Some(world_id(&original).unwrap()),
            status: Status::Conflict,
        },
        stage: "projection-publish-injected".into(),
        stage_id: world_id(&publish_stage).unwrap(),
        level_id: level_identity(&publish_stage).unwrap(),
        tree: fingerprint(&publish_stage).unwrap(),
        folder: "Valley (Recovered)".into(),
    };
    store(&state.join(PUBLISH_INTENT), &publish).unwrap();
    fs::remove_dir_all(&publish_stage).unwrap();
    copy_tree(&projected, &publish_stage).unwrap();
    assert!(recover_publication(&game, state).is_err());

    let intended = game.join("saves/Valley (Recovered)");
    fs::remove_dir_all(&publish_stage).unwrap();
    copy_tree(&projected, &publish_stage).unwrap();
    let mut moved = publish;
    moved.stage_id = world_id(&publish_stage).unwrap();
    moved.level_id = level_identity(&publish_stage).unwrap();
    moved.tree = fingerprint(&publish_stage).unwrap();
    store(&state.join(PUBLISH_INTENT), &moved).unwrap();
    move_new(&publish_stage, &intended).unwrap();
    let replacement = state.join("publication-replacement");
    copy_tree(&intended, &replacement).unwrap();
    fs::remove_dir_all(&intended).unwrap();
    fs::rename(replacement, &intended).unwrap();
    assert!(recover_publication(&game, state).is_err());
}

#[test]
fn archive_recovery_and_metadata_limit_reject_substitution_before_mutation() {
    let tmp = tempfile::tempdir().unwrap();
    let game = tmp.path().join("game");
    let run = game.join(".dimensions-run/a/game");
    fs::create_dir_all(run.join("saves")).unwrap();
    let source = world(&game, "Mesa", "old");
    prepare(&game, &run, &["Mesa".into()]).unwrap();
    fs::remove_dir_all(run.join("saves/Mesa")).unwrap();
    let state = run.parent().unwrap();
    let manifest: Manifest = load(&state.join(MANIFEST)).unwrap();
    let folder = archive_world(&game, state, &source, "Mesa", &manifest.worlds[0]).unwrap();
    let archived = game.join("backups").join(folder);
    let replacement = game.join("replacement");
    copy_tree(&archived, &replacement).unwrap();
    fs::remove_dir_all(&archived).unwrap();
    fs::rename(replacement, &archived).unwrap();
    assert!(recover_archive(&game, state).is_err());

    let manifest_path = state.join(MANIFEST);
    let before = fs::read(&manifest_path).unwrap();
    let oversized = "x".repeat(METADATA_LIMIT + 1);
    assert!(store(&manifest_path, &oversized).is_err());
    assert_eq!(fs::read(manifest_path).unwrap(), before);
}

#[test]
fn prepare_timings_and_cow_adoption_for_zero_one_and_multiple_worlds() {
    for count in [0_usize, 1, 3] {
        let tmp = tempfile::tempdir().unwrap();
        let game = tmp.path().join("game");
        let run = game.join(".dimensions-run/a/game");
        fs::create_dir_all(run.join("saves")).unwrap();
        let allowed: Vec<_> = (0..count)
            .map(|index| {
                let name = format!("World{index}");
                world(&game, &name, "payload");
                name
            })
            .collect();
        #[cfg(target_os = "macos")]
        let cow_before = COW_COPIES.load(std::sync::atomic::Ordering::Relaxed);
        let started = std::time::Instant::now();
        prepare(&game, &run, &allowed).unwrap();
        eprintln!(
            "projection prepare {count} world(s): {:?}",
            started.elapsed()
        );
        #[cfg(target_os = "macos")]
        if count > 0 {
            let cow = COW_COPIES.load(std::sync::atomic::Ordering::Relaxed) - cow_before;
            eprintln!("projection prepare {count} world(s): {cow} COW file clone(s)");
            assert!(cow > 0);
        }
    }
}
