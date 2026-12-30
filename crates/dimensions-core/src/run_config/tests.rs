use super::*;
use std::fs;

fn setup() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let temp = tempfile::tempdir().unwrap();
    let game = temp.path().canonicalize().unwrap().join("instance");
    fs::create_dir(&game).unwrap();
    let run = game.join(RUN_ROOT).join("attempt-1").join(RUN_GAME);
    fs::create_dir_all(run.parent().unwrap()).unwrap();
    (temp, game, run)
}

fn put(root: &Path, relative: &str, bytes: &[u8]) {
    let path = root.join(relative);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}

#[test]
fn prepare_snapshots_only_launch_inputs_and_keeps_control_data_outside_game_view() {
    let (_temp, game, run) = setup();
    for (path, bytes) in [
        ("options.txt", b"music:1".as_slice()),
        ("servers.dat", b"servers"),
        ("hotbar.nbt", b"hotbar"),
        ("config/mod.toml", b"enabled=true"),
        ("screenshots/shot.png", b"png"),
        ("resourcepacks/a.zip", b"resource"),
        ("shaderpacks/a.zip", b"shader"),
        ("mods/a.jar", b"jar"),
        ("mods/off.jar.disabled", b"disabled"),
        ("kubejs/server_scripts/main.js", b"script"),
        ("scripts/recipe.zs", b"recipe"),
        ("saves/world/level.dat", b"world"),
        ("launcher_accounts.json", b"credential"),
        ("backups/world.zip", b"backup"),
    ] {
        put(&game, path, bytes);
    }

    prepare(&game, &run).unwrap();

    for path in [
        "options.txt",
        "servers.dat",
        "hotbar.nbt",
        "config/mod.toml",
        "screenshots/shot.png",
        "resourcepacks/a.zip",
        "shaderpacks/a.zip",
        "mods/a.jar",
        "kubejs/server_scripts/main.js",
        "scripts/recipe.zs",
    ] {
        assert_eq!(
            fs::read(run.join(path)).unwrap(),
            fs::read(game.join(path)).unwrap()
        );
    }
    for path in [
        "saves",
        "launcher_accounts.json",
        "backups",
        "mods/off.jar.disabled",
        STATE_FILE,
        CONFLICT_DIR,
    ] {
        assert!(
            !run.join(path).exists(),
            "unexpected JVM-visible path: {path}"
        );
    }
    assert!(run.parent().unwrap().join(STATE_FILE).is_file());
}

#[test]
fn merge_three_ways_files_and_never_propagates_deletions_or_mod_changes() {
    let (_temp, game, run) = setup();
    put(&game, "options.txt", b"base options");
    put(&game, "servers.dat", b"base servers");
    put(&game, "config/source.toml", b"base source");
    put(&game, "config/deleted.toml", b"keep me");
    put(&game, "mods/a.jar", b"base jar");
    prepare(&game, &run).unwrap();

    put(&run, "options.txt", b"session options");
    put(&game, "servers.dat", b"new source servers");
    put(&run, "config/source.toml", b"new session source");
    put(&game, "config/source.toml", b"new source config");
    fs::remove_file(run.join("config/deleted.toml")).unwrap();
    put(&run, "screenshots/new.png", b"new screenshot");
    put(&run, "mods/a.jar", b"modified jar");
    put(&run, "mods/new.jar", b"new jar");

    let conflicts = merge(&game, &run).unwrap();

    assert_eq!(
        fs::read(game.join("options.txt")).unwrap(),
        b"session options"
    );
    assert_eq!(
        fs::read(game.join("servers.dat")).unwrap(),
        b"new source servers"
    );
    assert_eq!(
        fs::read(game.join("config/deleted.toml")).unwrap(),
        b"keep me"
    );
    assert_eq!(
        fs::read(game.join("screenshots/new.png")).unwrap(),
        b"new screenshot"
    );
    assert_eq!(fs::read(game.join("mods/a.jar")).unwrap(), b"base jar");
    assert!(!game.join("mods/new.jar").exists());
    assert_eq!(conflicts.len(), 1);
    assert_eq!(conflicts[0].path, "config/source.toml");
    assert_eq!(
        fs::read(conflicts[0].current.as_ref().unwrap()).unwrap(),
        b"new source config"
    );
    assert_eq!(
        fs::read(&conflicts[0].session).unwrap(),
        b"new session source"
    );
}

#[test]
fn interrupted_merge_retry_does_not_replace_a_newer_external_edit() {
    let (_temp, game, run) = setup();
    put(&game, "config/a.toml", b"a0");
    put(&game, "config/b.toml", b"b0");
    prepare(&game, &run).unwrap();
    put(&run, "config/a.toml", b"a-session");
    put(&run, "config/b.toml", b"b-session");

    let error = merge_inner(&game, &run, Some(1)).unwrap_err();
    assert!(error.contains("interrupted"));
    assert_eq!(fs::read(game.join("config/a.toml")).unwrap(), b"a-session");
    put(&game, "config/a.toml", b"a-newer");

    let rows = merge(&game, &run).unwrap();
    assert_eq!(fs::read(game.join("config/a.toml")).unwrap(), b"a-newer");
    assert_eq!(fs::read(game.join("config/b.toml")).unwrap(), b"b-session");
    let row = rows.iter().find(|row| row.path == "config/a.toml").unwrap();
    assert_eq!(fs::read(row.current.as_ref().unwrap()).unwrap(), b"a-newer");
    assert_eq!(fs::read(&row.session).unwrap(), b"a-session");
}

#[test]
fn conflict_resolution_is_explicit_retry_safe_and_preserves_newer_data() {
    let (_temp, game, run) = setup();
    put(&game, "options.txt", b"base");
    prepare(&game, &run).unwrap();
    put(&game, "options.txt", b"source");
    put(&run, "options.txt", b"session");
    let row = merge(&game, &run).unwrap().pop().unwrap();

    put(&game, "options.txt", b"newer");
    assert!(resolve(&game, &row.id, true).is_err());
    assert_eq!(fs::read(game.join("options.txt")).unwrap(), b"newer");
    let pending = conflicts(&game).unwrap();
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0].id, row.id);
    resolve(&game, &row.id, false).unwrap();
    resolve(&game, &row.id, false).unwrap();
    assert!(conflicts(&game).unwrap().is_empty());
    assert!(merge(&game, &run).unwrap().is_empty());
    assert_eq!(fs::read(game.join("options.txt")).unwrap(), b"newer");

    let run2 = game.join(RUN_ROOT).join("attempt-2").join(RUN_GAME);
    fs::create_dir(run2.parent().unwrap()).unwrap();
    prepare(&game, &run2).unwrap();
    put(&game, "options.txt", b"source-2");
    put(&run2, "options.txt", b"session-2");
    let row2 = merge(&game, &run2).unwrap().pop().unwrap();
    resolve(&game, &row2.id, true).unwrap();
    resolve(&game, &row2.id, true).unwrap();
    assert_eq!(fs::read(game.join("options.txt")).unwrap(), b"session-2");
    assert!(conflicts(&game).unwrap().is_empty());
}

#[test]
fn unclassified_returns_relative_unknown_and_changed_pack_inputs() {
    let (_temp, game, run) = setup();
    put(&game, "mods/a.jar", b"a");
    put(&game, "mods/unchanged.jar", b"same");
    put(&game, "kubejs/server_scripts/base.js", b"base");
    prepare(&game, &run).unwrap();

    put(&run, "mods/a.jar", b"modified");
    put(&run, "mods/new.jar", b"new");
    put(&run, "kubejs/server_scripts/new.js", b"new script");
    put(&run, "crash-reports/report.txt", b"report");
    put(&run, ".dimensions-temp/transient", b"temporary");

    assert_eq!(
        unclassified(&run).unwrap(),
        vec![
            PathBuf::from("crash-reports"),
            PathBuf::from("kubejs/server_scripts/new.js"),
            PathBuf::from("mods/a.jar"),
            PathBuf::from("mods/new.jar"),
        ]
    );
}

#[cfg(unix)]
#[test]
fn prepare_rejects_links_in_allowlisted_trees() {
    use std::os::unix::fs::symlink;

    let (_temp, game, run) = setup();
    put(&game, "outside", b"secret");
    fs::create_dir(game.join("config")).unwrap();
    symlink(game.join("outside"), game.join("config/linked.toml")).unwrap();
    assert!(prepare(&game, &run).unwrap_err().contains("link"));
}
