use super::*;
use crate::library::{self, Loader};

#[cfg(unix)]
#[test]
fn jdk_reads_only_the_projected_menu_and_cannot_enter_on_launcher_eof() {
    use std::io::Write;
    use std::process::Command;
    let (root, row, game) = fixture();
    let root = root.path();
    let original = game.join("saves/Unknown");
    fs::create_dir_all(&original).unwrap();
    fs::write(original.join("level.dat"), b"original").unwrap();
    let attempt = uuid::Uuid::now_v7().to_string();
    let run = prepare(root, &game, &row, &attempt).unwrap();
    let source = root.join("Main.java");
    fs::write(
        &source,
        r#"package net.minecraft.client.main;
        import java.nio.file.*;
        import java.util.*;
        public class Main {
            public static void main(String[] args) throws Exception {
                List<String> a=Arrays.asList(args);
                Path game=Paths.get(a.get(a.indexOf("--gameDir")+1));
                if (!game.equals(Paths.get("").toAbsolutePath()) ||
                    !game.equals(Paths.get(System.getProperty("user.home"))) ||
                    !game.equals(Paths.get(System.getenv("HOME"))) ||
                    !Paths.get(System.getProperty("java.io.tmpdir")).startsWith(game) ||
                    Files.exists(game.resolve("saves/Unknown"))) throw new AssertionError();
                Files.write(game.resolve("options.txt"),new byte[]{1});
            }
        }"#,
    )
    .unwrap();
    assert!(
        Command::new("javac")
            .args(["--release", "8", "-d"])
            .arg(&run.temp)
            .arg(source)
            .status()
            .unwrap()
            .success()
    );
    fs::write(
        run.temp.join("AuthenticatedLaunch.class"),
        include_bytes!(concat!(env!("OUT_DIR"), "/AuthenticatedLaunch.class")),
    )
    .unwrap();
    for gate in [false, true] {
        let mut cmd = super::super::command(
            super::super::tests::installation(21, "release", "34"),
            &row,
            &run.view,
            &root.join("cache"),
            &run.temp,
            None,
            None,
        )
        .unwrap();
        cmd.stderr(std::process::Stdio::piped());
        let mut child = cmd.spawn().unwrap();
        if gate {
            child.stdin.take().unwrap().write_all(&[1]).unwrap();
        }
        let out = child.wait_with_output().unwrap();
        assert_eq!(
            out.status.success(),
            gate,
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(run.view.join("options.txt").exists(), gate);
    }
    assert!(!game.join("options.txt").exists());
    assert_eq!(fs::read(original.join("level.dat")).unwrap(), b"original");
}

fn fixture() -> (tempfile::TempDir, Instance, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let row = library::create(
        &root.path().join("instances"),
        "Original".into(),
        "26.3".into(),
        Loader::Vanilla,
    )
    .unwrap();
    let game = super::super::game_dir(root.path(), &row.id)
        .unwrap()
        .canonicalize()
        .unwrap();
    (root, row, game)
}

#[test]
fn menu_server_and_direct_use_only_physical_admissions_and_leave_no_preflight_intent() {
    let (root, row, game) = fixture();
    let root = root.path();
    let safe = game.join("saves/Allowed");
    let unknown = game.join("saves/Old");
    for world in [&safe, &unknown] {
        fs::create_dir_all(world).unwrap();
        fs::write(world.join("level.dat"), b"old").unwrap();
    }
    let env = world_trust::environment(&game, &row).unwrap();
    world_trust::admit(root, &safe, &env).unwrap();
    for (server, direct) in [(None, false), (Some("example.org"), false), (None, true)] {
        let attempt = uuid::Uuid::now_v7().to_string();
        let run = prepare(root, &game, &row, &attempt).unwrap();
        let view = &run.view;
        assert!(!view.join("saves/Old").exists());
        assert_ne!(
            world_id(&view.join("saves/Allowed")).unwrap(),
            world_id(&safe).unwrap()
        );
        let mut cmd = super::super::command(
            super::super::tests::installation(25, "release", "34"),
            &row,
            view,
            &root.join("cache"),
            &run.temp,
            Some(("Player", "123")),
            server,
        )
        .unwrap();
        let id = world_id(&safe).unwrap();
        super::super::quick_play::prepare(
            &mut cmd,
            root,
            &row,
            view,
            &run.temp,
            direct.then_some(&id),
        )
        .unwrap();
        assert_eq!(cmd.get_current_dir(), Some(view.as_path()));
        assert!(
            cmd.get_envs()
                .any(|(name, value)| name == "HOME" && value == Some(view.as_os_str()))
        );
        let args = cmd
            .get_args()
            .map(|s| s.to_str().unwrap())
            .collect::<Vec<_>>();
        assert!(
            args.windows(2)
                .any(|a| a == ["--gameDir", view.to_str().unwrap()])
        );
        assert!(args.contains(&format!("-Duser.home={}", view.display()).as_str()));
        assert!(args.contains(&"--wait-for-launcher"));
        assert_eq!(args.contains(&"--quickPlaySingleplayer"), direct);
        assert_eq!(args.contains(&"--quickPlayMultiplayer"), server.is_some());
        assert!(
            args.windows(2)
                .any(|a| a == ["--quickPlayPath", ".dimensions-temp/quick-play.json"])
        );
        let bad = world_id(&unknown).unwrap();
        assert!(
            super::super::quick_play::prepare(&mut cmd, root, &row, view, &run.temp, Some(&bad))
                .is_err()
        );
        drop(run);
        ensure_settled(&game).unwrap();
        assert!(!game.join(run_config::RUN_ROOT).join(&attempt).exists());
    }
}

#[test]
fn recovery_preserves_crash_writes_and_maps_projected_identity_once() {
    let (root, row, game) = fixture();
    let root = root.path();
    let attempt = uuid::Uuid::now_v7().to_string();
    let run = prepare(root, &game, &row, &attempt).unwrap();
    let world = run.view.join("saves/New");
    let evidence = run.temp.join("quick-play.json");
    run.arm().unwrap();
    fs::create_dir(&world).unwrap();
    fs::write(world.join("level.dat"), b"new").unwrap();
    fs::write(evidence,br#"[{"type":"singleplayer","id":"New","lastPlayedTime":"2026-01-01","gamemode":"survival"}]"#).unwrap();
    assert!(super::super::instance_lock(root, &row.id).is_err());
    assert!(crate::migration::duplicate(root, &row.id, "Bad copy".into()).is_err());
    assert!(
        crate::preferences::relocate(root, "", root.join("moved").to_str().unwrap().to_owned())
            .is_err()
    );
    assert!(reclaim(root, &game, &uuid::Uuid::now_v7().to_string(), false).is_err());
    let first = reclaim(root, &game, &attempt, false).unwrap();
    let published = game.join("saves/New");
    let id = world_id(&published).unwrap();
    assert_eq!(first.target, Some(PlayedTarget::World(id)));
    assert!(
        world_trust::permitted(
            root,
            &published,
            &world_trust::environment(&game, &row).unwrap()
        )
        .unwrap()
    );
    let retry = reclaim(root, &game, &attempt, false).unwrap();
    assert_eq!(retry.target, first.target);
    retry.retire().unwrap();
    ensure_settled(&game).unwrap();
    assert_eq!(fs::read_dir(game.join("saves")).unwrap().count(), 1);
    assert_eq!(fs::read(published.join("level.dat")).unwrap(), b"new");
}
