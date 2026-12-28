use super::*;
use serde_json::{Value, json};
use std::fs;
use tempfile::tempdir;

fn entry(loader: &str, mappings: &str) -> Value {
    let common: Vec<_> = RUNTIME[..5].iter().map(|(module, version, size, sha1)| json!({
        "name": format!("{module}:{version}"), "url": "https://maven.fabricmc.net/", "size": size, "sha1": sha1,
    })).collect();
    json!({
        "loader": {"version": loader, "maven": format!("net.fabricmc:fabric-loader:{loader}"), "stable": false},
        "intermediary": {"version": mappings, "maven": format!("net.fabricmc:intermediary:{mappings}")},
        "launcherMeta": {
            "version": 2, "min_java_version": 8,
            "mainClass": {"client": "net.fabricmc.loader.impl.launch.knot.KnotClient"},
            "libraries": {
                "common": common,
                "client": [{"name": "net.fabricmc:sponge-mixin:0.17.4+mixin.0.8.7", "url": "https://maven.fabricmc.net/",
                    "sha1": "5f66cc9f59b8efaa942155a3d5a30599bf6640dd", "size": 1539080}],
                "development": [{"name": "io.github.llamalad7:mixinextras-fabric:0.5.5"}],
                "server": [{"name": "server:only:1"}]
            }
        }
    })
}

#[test]
fn catalog_requires_a_compatible_client_and_exact_coordinates() {
    let mut old = entry("0.19.2", "1.21.1");
    old["launcherMeta"]["mainClass"]["client"] =
        json!("net.fabricmc.loader.launch.knot.KnotClient");
    let mut mismatch = entry("0.19.3", "1.21.1");
    mismatch["loader"]["maven"] = json!("net.fabricmc:fabric-loader:0.20.1");
    let mut wrong_java = entry("0.19.4", "1.21.1");
    wrong_java["launcherMeta"]["min_java_version"] = json!(25);
    let rows = json!([
        old, mismatch, wrong_java, {"launcherMeta": {"mainClass":"net.minecraft.launchwrapper.Launch"}},
        entry("0.16.9", "1.21.1"), entry("0.16.14", "1.21.1"), entry("0.16.9", "1.21.1"),
        entry("0.18.6", "0.0.0"), entry("0.20.1", "1.21.10"), entry("0.19.5", "1.21.1")
    ]);
    let choices = meta::versions(
        Game::new("1.21.1").unwrap(),
        &serde_json::to_vec(&rows).unwrap(),
    )
    .unwrap();
    assert_eq!(
        choices.into_values().rev().collect::<Vec<_>>(),
        ["0.19.5", "0.16.14", "0.16.9"]
    );
    let rows = json!([
        entry("0.17.3", "0.0.0"),
        entry("0.19.0", "26.1"),
        entry("0.19.5", "0.0.0")
    ]);
    let choices = meta::versions(
        Game::new("26.1").unwrap(),
        &serde_json::to_vec(&rows).unwrap(),
    )
    .unwrap();
    assert_eq!(choices.into_values().collect::<Vec<_>>(), ["0.19.5"]);
}

#[test]
fn rejects_bad_profiles_before_building_paths_or_fetching_pins() {
    let game = Game::new("1.20.5").unwrap();
    for (key, value) in [
        ("name", json!("org.ow2.asm:asm:9/../../other")),
        ("name", json!("org.ow2.asm:asm-tree:9.9")),
        ("url", json!("https://maven.fabricmc.net.evil.test/")),
        ("size", json!(0)),
        ("size", json!(33 * 1024 * 1024)),
        ("sha1", json!("not-a-hash")),
        ("sha1", Value::Null),
    ] {
        let mut bad = entry("0.19.5", "1.20.5");
        bad["launcherMeta"]["libraries"]["common"][0][key] = value;
        assert!(Meta::parse(&serde_json::to_vec(&bad).unwrap(), game, "0.19.5").is_err());
    }
    for loader in [
        "0.11.7",
        "0.14.25",
        "01.20.1",
        "0.20.1/..",
        "1.2",
        "0.20.1?",
        "0.20.1-beta",
        "0.20.999999",
    ] {
        assert!(!valid_loader(loader));
    }
    for id in [
        "1.20.4-invalid",
        "23w01a",
        "../26.3",
        "1.21.1%2f",
        "26.1#",
        "26.1\\x",
        "1.21.1/other",
    ] {
        assert!(Game::new(id).is_err());
    }
}

fn cache_profile(root: &Path, id: &str) -> std::path::PathBuf {
    let game = Game::new(id).unwrap();
    let bytes = serde_json::to_vec(&entry("0.19.5", game.mappings)).unwrap();
    let profile = Profile {
        game: id,
        meta: Meta::parse(&bytes, game, "0.19.5").unwrap(),
        loader: Pin {
            size: 1_984_980,
            sha1: "ff9e65cffca4a67f31523e1807fe0855940fcbfa".into(),
        },
        intermediary: match id {
            "1.21.1" => Pin {
                size: 657_725,
                sha1: "4b96f58657aa282efa6bb8ae9369c2d42cf96e8c".into(),
            },
            "25w46a" => Pin {
                size: 795_228,
                sha1: "0b91a07024df8ea24d8791763a6ae6b6162216c4".into(),
            },
            _ => Pin::known(INTERMEDIARY, game.mappings).unwrap(),
        },
    };
    let file = root.join("fabric").join(id).join("0.19.5.json");
    cache::store(&file, &profile).unwrap();
    file
}

#[test]
fn offline_profiles_preserve_client_libraries_and_mapping_identity() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    download::cache_only(true, || {
        for game in [
            "1.21.1",
            "25w46a",
            "26.1-snapshot-1",
            "26w14a",
            "26.4.1-rc-4",
        ] {
            assert!(resolve(root, game, "0.19.5").is_err());
            cache_profile(root, game);
            assert_eq!(versions(root, game).unwrap(), ["0.19.5"]);
            let files = resolve(root, game, "0.19.5").unwrap();
            assert_eq!(files.len(), 8);
            assert!(
                files[5]
                    .url
                    .ends_with("/sponge-mixin-0.17.4+mixin.0.8.7.jar")
            );
            assert_eq!(files[5].size, 1_539_080);
            assert_eq!(files[6].sha1, "ff9e65cffca4a67f31523e1807fe0855940fcbfa");
            assert!(files[6].path.ends_with("fabric-loader-0.19.5.jar"));
            let source = if game.starts_with("26") {
                "0.0.0"
            } else {
                game
            };
            assert_eq!(
                files[7].url,
                format!(
                    "https://maven.fabricmc.net/net/fabricmc/intermediary/{source}/intermediary-{source}.jar"
                )
            );
            assert!(files[7].path.ends_with(format!("intermediary-{game}.jar")));
        }
        for game in ["1.21.11", "26.3", "26.4.1"] {
            assert_eq!(versions(root, game).unwrap(), ["0.20.1"]);
            assert_eq!(resolve(root, game, "0.20.1").unwrap()[6].size, 1_988_880);
        }
    });
}

#[test]
fn offline_revalidates_cached_metadata_and_rejects_cross_game_profiles() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    let source = cache_profile(root, "26.1");
    let dest = cache_profile(root, "26.2");
    fs::copy(&source, &dest).unwrap();
    download::cache_only(true, || {
        assert!(resolve(root, "26.2", "0.19.5").is_err());
        let mut profile: Value = serde_json::from_slice(&fs::read(&source).unwrap()).unwrap();
        profile["intermediary"]["size"] = json!(123);
        fs::write(&source, serde_json::to_vec(&profile).unwrap()).unwrap();
        assert!(resolve(root, "26.1", "0.19.5").is_err());
        assert!(versions(root, "26.1").unwrap().is_empty());
        fs::File::create(source)
            .unwrap()
            .set_len(MAX_PROFILE + 1)
            .unwrap();
        assert!(resolve(root, "26.1", "0.19.5").is_err());
    });
}

#[cfg(unix)]
#[test]
fn refuses_linked_profile_directories() {
    let root = tempdir().unwrap();
    let outside = tempdir().unwrap();
    cache_profile(outside.path(), "1.21.1");
    std::os::unix::fs::symlink(outside.path().join("fabric"), root.path().join("fabric")).unwrap();
    download::cache_only(true, || {
        assert!(resolve(root.path(), "1.21.1", "0.19.5").is_err());
        assert!(versions(root.path(), "1.21.1").is_err());
    });
}
