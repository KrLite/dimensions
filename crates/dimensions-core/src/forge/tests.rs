use super::*;
use std::{env, fs};

pub(super) fn instance(version: &str) -> Instance {
    serde_json::from_value(serde_json::json!({
        "id": "test", "name": "Test", "version": GAME,
        "loader": {"type":"Forge", "version": version}
    }))
    .unwrap()
}

#[test]
fn catalog_intersects_official_coordinates_and_sorts_numerically() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    download::cache_only(true, || {
        assert_eq!(versions(root, GAME).unwrap(), [VERSION]);
        assert!(versions(root, "1.21.11").unwrap().is_empty());
        assert!(versions(root, "1.20.1/..").is_err());
        cache::write(
            root,
            Path::new(CATALOG),
            b"<versions>
            <version>1.20.1-47.4.5</version><version>1.20.1-47.4.10</version>
            <version>1.20.1-47.4.5</version><version>1.20.1-47.2.0</version>
            <version>1.20.1-47.4.7</version><version>1.20.1-47.4.999</version>
            <version>1.20.1-47.4.10-rc</version><version>1.20.1-47.4.010</version>
            <version>1.20.10-47.4.5</version><version>1.20.1-47.4.32/..</version>
        </versions>",
        )
        .unwrap();
        assert_eq!(
            versions(root, GAME).unwrap(),
            ["1.20.1-47.4.10", "1.20.1-47.4.5", "1.20.1-47.2.0"]
        );
        cache::write(
            root,
            Path::new(CATALOG),
            b"<versions><version>1.20.1-47.4.5",
        )
        .unwrap();
        assert!(versions(root, GAME).is_err());
    });
}

#[test]
fn wrong_game_unknown_build_and_argument_injection_are_rejected() {
    let mut row = instance(VERSION);
    row.version = "1.20.2".into();
    assert!(supported(&row).is_err());
    for bad in [
        "47.4.32",
        "1.20.1-47.4.7",
        "1.20.1-47.4.32/-javaagent",
        "1.20.1-47.4.32@other",
        "1.20.2-48.1.0",
    ] {
        assert!(supported(&instance(bad)).is_err());
    }
    row.loader = Loader::Vanilla;
    assert!(!supported(&row).unwrap());
}

#[test]
fn cancellation_and_offline_tampering_never_reach_java() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let path = PathBuf::from(format!(
        "libraries/net/minecraftforge/forge/{VERSION}/forge-{VERSION}-installer.jar"
    ));
    let get = |cancel| installer(root, VERSION, &AtomicBool::new(cancel), &|_, _, _, _| {});
    download::cache_only(true, || {
        assert!(get(true).unwrap_err().contains("Cancelled"));
        assert!(get(false).unwrap_err().contains("not cached"));
        assert!(!root.join("libraries").exists());
        let bytes = b"not the official installer";
        cache::write(root, &path, bytes).unwrap();
        cache::write(
            root,
            &path.with_extension("jar.sha256"),
            format!("{:x}", Sha256::digest(bytes)).as_bytes(),
        )
        .unwrap();
        assert!(get(false).unwrap_err().contains("SHA-256 mismatch"));
        let wrong = Artifact {
            path: "versions/1.20.1/1.20.1.jar".into(),
            url: String::new(),
            size: 23_028_853,
            sha1: "0".repeat(40),
        };
        assert!(
            install(
                &instance(VERSION),
                root,
                root,
                &[wrong],
                &AtomicBool::new(false),
                &|_, _, _, _| {}
            )
            .unwrap_err()
            .contains("official Minecraft")
        );
    });
}

// Opt in explicitly: this downloads the real catalog, vanilla client and Forge
// dependencies into a disposable cache. --dry-run loads the entry point, not the game.
#[test]
#[ignore = "requires network and JAVA_HOME pointing to Java 17"]
fn official_client() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("runtime cache");
    let java = PathBuf::from(env::var_os("JAVA_HOME").unwrap()).join("bin/java");
    let versions = versions(&root, GAME).unwrap();
    assert!(versions.contains(&VERSION.to_owned()));
    assert!(versions.contains(&"1.20.1-47.2.0".to_owned()));
    assert!(root.join(CATALOG).is_file());
    eprintln!("{} supported Forge releases", versions.len());
    let row = instance(VERSION);
    let cancel = AtomicBool::new(false);
    let progress = |_, _, _, _| {};
    let client = [Artifact {
        path: "versions/1.20.1/1.20.1.jar".into(),
        url: "https://piston-data.mojang.com/v1/objects/0c3ec587af28e5a785c0b4a7b8a30f9a8f78f838/client.jar".into(),
        size: 23_028_853,
        sha1: "0c3ec587af28e5a785c0b4a7b8a30f9a8f78f838".into(),
    }];
    download::fetch_game(&root, &client, &cancel, &progress, false).unwrap();
    let libraries = install(&row, &root, &java, &client, &cancel, &progress).unwrap();
    let mut cmd = crate::neo_patch::java_command(&java, &root).unwrap();
    cmd.args(["--dry-run", "-Djava.awt.headless=true"]);
    jvm(&mut cmd, &row, &root, &libraries).unwrap();
    cmd.arg("-cp")
        .arg(env::join_paths(&libraries).unwrap())
        .arg(MAIN);
    game_args(&mut cmd, &row).unwrap();
    let output = cmd.stderr(std::process::Stdio::piped()).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    download::cache_only(true, || {
        let missing_java = root.join("missing-java");
        let offline = || install(&row, &root, &missing_java, &client, &cancel, &progress);
        assert_eq!(offline().unwrap(), libraries);
        let patched = root.join(format!(
            "libraries/net/minecraftforge/forge/{VERSION}/forge-{VERSION}-client.jar"
        ));
        fs::write(patched, b"corrupt").unwrap();
        assert!(offline().is_err());
    });
}
