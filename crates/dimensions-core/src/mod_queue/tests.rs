use super::*;
use std::fs;

fn game() -> tempfile::TempDir {
    let game = tempfile::tempdir().unwrap();
    fs::create_dir(game.path().join("mods")).unwrap();
    fs::write(game.path().join("mods/Alpha.jar"), b"alpha").unwrap();
    game
}

#[test]
fn edits_are_serial_staged_and_reads_choose_the_effective_game() {
    let game = game();
    edit(game.path(), |staged| {
        fs::rename(
            staged.join("mods/Alpha.jar"),
            staged.join("mods/Alpha.jar.disabled"),
        )
        .map_err(|error| error.to_string())
    })
    .unwrap();
    assert!(game.path().join("mods/Alpha.jar").is_file());
    assert!(!game.path().join("mods/Alpha.jar.disabled").exists());

    edit(game.path(), |staged| {
        assert!(staged.join("mods/Alpha.jar.disabled").is_file());
        fs::write(staged.join("mods/Beta.jar"), b"beta").map_err(|error| error.to_string())
    })
    .unwrap();
    assert!(has_pending(game.path()).unwrap());
    read(game.path(), |effective| {
        assert!(effective.join("mods/Alpha.jar.disabled").is_file());
        assert!(effective.join("mods/Beta.jar").is_file());
        Ok(())
    })
    .unwrap();

    let preview = preview(game.path()).unwrap().unwrap();
    assert!(!preview.conflicted);
    assert_eq!(preview.changes.len(), 3);
}

#[test]
fn baseline_rejects_symbolic_and_hard_linked_mods() {
    let game = game();
    let mods = game.path().join("mods");
    fs::hard_link(mods.join("Alpha.jar"), mods.join("Alias.jar")).unwrap();
    assert!(edit(game.path(), |_| Ok(())).is_err());
    fs::remove_file(mods.join("Alias.jar")).unwrap();
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink("Alpha.jar", mods.join("Alias.jar")).unwrap();
        assert!(edit(game.path(), |_| Ok(())).is_err());
    }
}

#[test]
fn external_changes_are_merged_only_when_the_pending_side_is_untouched() {
    let game = game();
    edit(game.path(), |staged| {
        fs::write(staged.join("mods/Beta.jar"), b"beta").map_err(|error| error.to_string())
    })
    .unwrap();
    fs::write(game.path().join("mods/External.jar"), b"external").unwrap();
    let conflicted = preview(game.path()).unwrap().unwrap();
    assert!(conflicted.conflicted);
    let rebased = resolve(
        game.path(),
        &conflicted.fingerprint,
        Resolution::KeepPending,
        || Ok(()),
    )
    .unwrap()
    .unwrap();
    assert!(!rebased.conflicted);
    read(game.path(), |effective| {
        assert_eq!(
            fs::read(effective.join("mods/External.jar")).unwrap(),
            b"external"
        );
        assert_eq!(fs::read(effective.join("mods/Beta.jar")).unwrap(), b"beta");
        Ok(())
    })
    .unwrap();

    fs::write(game.path().join("mods/Alpha.jar"), b"outside").unwrap();
    edit(game.path(), |staged| {
        fs::write(staged.join("mods/Alpha.jar"), b"inside").map_err(|error| error.to_string())
    })
    .unwrap();
    let collision = preview(game.path()).unwrap().unwrap();
    assert!(collision.conflicted);
    assert!(
        resolve(
            game.path(),
            &collision.fingerprint,
            Resolution::KeepPending,
            || Ok(()),
        )
        .is_err()
    );
}

#[test]
fn apply_revalidates_then_switches_the_whole_set_idempotently() {
    let game = game();
    edit(game.path(), |staged| {
        fs::remove_file(staged.join("mods/Alpha.jar")).map_err(|error| error.to_string())?;
        fs::write(staged.join("mods/Beta.jar"), b"beta").map_err(|error| error.to_string())
    })
    .unwrap();
    let planned = preview(game.path()).unwrap().unwrap();
    apply_locked(game.path(), &planned.fingerprint).unwrap();
    assert!(!has_pending(game.path()).unwrap());
    assert!(!game.path().join("mods/Alpha.jar").exists());
    assert_eq!(
        fs::read(game.path().join("mods/Beta.jar")).unwrap(),
        b"beta"
    );
    recover_locked(game.path()).unwrap();
    assert!(ensure_settled(game.path()).is_ok());
}

#[test]
fn session_checks_run_before_queue_creation_and_resolution() {
    let game = game();
    let mut edited = false;
    assert!(
        edit_checked(
            game.path(),
            || Err("session changed".into()),
            |_| {
                edited = true;
                Ok(())
            },
        )
        .is_err()
    );
    assert!(!edited && !has_pending(game.path()).unwrap());

    edit(game.path(), |staged| {
        fs::write(staged.join("mods/Beta.jar"), b"beta").map_err(|error| error.to_string())
    })
    .unwrap();
    let shown = preview(game.path()).unwrap().unwrap();
    assert!(
        resolve(
            game.path(),
            &shown.fingerprint,
            Resolution::Discard,
            || Err("session changed".into()),
        )
        .is_err()
    );
    assert!(has_pending(game.path()).unwrap());
}

#[test]
fn empty_failed_and_read_only_paths_leave_no_queue_or_lock() {
    let game = game();
    edit(game.path(), |_| Ok(())).unwrap();
    assert!(!has_pending(game.path()).unwrap());
    assert!(edit(game.path(), |_| Err::<(), _>("failed".into())).is_err());
    assert!(!has_pending(game.path()).unwrap());

    let other = tempfile::tempdir().unwrap();
    effective(other.path(), |path| {
        assert_eq!(path, other.path());
        Ok(())
    })
    .unwrap();
    recover_locked(other.path()).unwrap();
    assert!(!other.path().join(LOCK).exists());
}

#[test]
fn unknown_retirement_names_and_partial_publish_are_never_trusted() {
    let game = game();
    for name in [APPLIED, DISCARDED] {
        fs::create_dir(game.path().join(name)).unwrap();
        fs::write(game.path().join(name).join("owned-by-user"), b"keep").unwrap();
    }
    recover_locked(game.path()).unwrap();
    assert!(game.path().join(APPLIED).join("owned-by-user").is_file());
    assert!(game.path().join(DISCARDED).join("owned-by-user").is_file());

    edit(game.path(), |staged| {
        fs::write(staged.join("mods/Beta.jar"), b"beta").map_err(|error| error.to_string())
    })
    .unwrap();
    fs::create_dir(plan(game.path()).join(PUBLISH)).unwrap();
    fs::write(
        plan(game.path()).join(PUBLISH).join("partial.jar"),
        b"partial",
    )
    .unwrap();
    let shown = preview(game.path()).unwrap().unwrap();
    assert!(apply_locked(game.path(), &shown.fingerprint).is_err());
    assert!(!game.path().join("mods/Beta.jar").exists());
    assert!(preview(game.path()).unwrap().is_some());
}

#[test]
fn regular_subdirectories_survive_staging_and_apply() {
    let game = game();
    fs::create_dir(game.path().join("mods/disabled")).unwrap();
    fs::write(game.path().join("mods/disabled/Optional.jar"), b"optional").unwrap();
    edit(game.path(), |staged| {
        fs::write(staged.join("mods/Beta.jar"), b"beta").map_err(|error| error.to_string())
    })
    .unwrap();
    let shown = preview(game.path()).unwrap().unwrap();
    apply_locked(game.path(), &shown.fingerprint).unwrap();
    assert_eq!(
        fs::read(game.path().join("mods/disabled/Optional.jar")).unwrap(),
        b"optional"
    );
}

#[test]
fn applied_staged_swap_keeps_a_working_real_undo() {
    use sha2::{Digest, Sha512};
    let game = game();
    edit(game.path(), |staged| {
        let mods = staged.join("mods");
        let old = mods.join("Alpha.jar");
        let old_hash = format!("{:x}", Sha512::digest(b"alpha"));
        let mut replacement =
            tempfile::NamedTempFile::new_in(&mods).map_err(|error| error.to_string())?;
        use std::io::Write;
        replacement
            .write_all(b"beta")
            .map_err(|error| error.to_string())?;
        replacement
            .as_file()
            .sync_all()
            .map_err(|error| error.to_string())?;
        crate::swap::replace(
            staged,
            &old,
            &old_hash,
            vec![(replacement, mods.join("Beta.jar"))],
        )
    })
    .unwrap();
    let shown = preview(game.path()).unwrap().unwrap();
    apply_locked(game.path(), &shown.fingerprint).unwrap();
    assert_eq!(
        fs::read(game.path().join("mods/Beta.jar")).unwrap(),
        b"beta"
    );
    let row = crate::library::create(
        &game.path().join("instances"),
        "Replaced".into(),
        "26.3".into(),
        crate::library::Loader::Vanilla,
    )
    .unwrap();
    let environment = crate::world_trust::environment(game.path(), &row).unwrap();
    let trial = game
        .path()
        .join(".dimensions-run")
        .join(uuid::Uuid::now_v7().to_string());
    fs::create_dir_all(&trial).unwrap();
    let view = trial.join("game");
    crate::run_config::prepare(game.path(), &view).unwrap();
    assert_eq!(
        crate::world_trust::environment(&view, &row).unwrap(),
        environment
    );
    edit(game.path(), |staged| {
        fs::write(staged.join("mods/New.jar"), b"new").map_err(message)
    })
    .unwrap();
    let shown = preview(game.path()).unwrap().unwrap();
    resolve(game.path(), &shown.fingerprint, Resolution::Discard, || {
        Ok(())
    })
    .unwrap();
    crate::swap::undo(game.path()).unwrap();
    assert_eq!(
        fs::read(game.path().join("mods/Alpha.jar")).unwrap(),
        b"alpha"
    );
}

#[test]
fn apply_and_discard_reject_stale_confirmation() {
    let game = game();
    edit(game.path(), |staged| {
        fs::write(staged.join("mods/Beta.jar"), b"beta").map_err(|error| error.to_string())
    })
    .unwrap();
    let shown = preview(game.path()).unwrap().unwrap();
    fs::write(game.path().join("mods/Alpha.jar"), b"changed").unwrap();
    assert!(apply_locked(game.path(), &shown.fingerprint).is_err());
    assert!(
        resolve(game.path(), &shown.fingerprint, Resolution::Discard, || Ok(
            ()
        ))
        .is_err()
    );
    let fresh = preview(game.path()).unwrap().unwrap();
    assert!(
        resolve(game.path(), &fresh.fingerprint, Resolution::Discard, || Ok(
            ()
        ),)
        .unwrap()
        .is_none()
    );
    assert_eq!(
        fs::read(game.path().join("mods/Alpha.jar")).unwrap(),
        b"changed"
    );
}
