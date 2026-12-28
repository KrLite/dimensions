use super::*;

const VANILLA: &str = r#"{"components":[{"uid":"net.minecraft","version":"26.4.1"}]}"#;
const FABRIC_PACK: &str = r#"{"components":[
    {"uid":"net.fabricmc.fabric-loader","version":"0.16.14"},
    {"uid":"net.fabricmc.intermediary"},
    {"uid":"net.minecraft","version":"1.21.11"}
]}"#;

fn instance(game: &str, pack: &str, cfg: &str) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join(game)).unwrap();
    fs::write(dir.path().join("mmc-pack.json"), pack).unwrap();
    fs::write(dir.path().join("instance.cfg"), cfg).unwrap();
    dir
}

fn candidate(source: &Path) -> Candidate {
    let mut found = candidates(source).unwrap();
    assert_eq!(found.len(), 1);
    found.pop().unwrap()
}

#[test]
fn unversioned_vanilla_and_fabric_keep_the_original_instance_layouts() {
    let dir = instance(
        ".minecraft",
        VANILLA,
        "name=Opal\nOverrideMemory=true\nMaxMemAlloc=4096",
    );
    let root = dir.path();
    let vanilla = candidate(root);
    assert_eq!(vanilla.name, "Opal");
    assert_eq!(vanilla.memory, Some(4096));
    assert_eq!(vanilla.version, "26.4.1");
    assert_eq!(vanilla.loader, Loader::Vanilla);
    assert_eq!(vanilla.format, "mmc-pack.json");
    assert!(!vanilla.shared);
    assert_eq!(vanilla.game, root.join(".minecraft"));
    assert_eq!(
        vanilla.descriptors,
        [root.join("mmc-pack.json"), root.join("instance.cfg")]
    );
    fs::write(root.join("instance.cfg"), "name=Renamed").unwrap();
    assert_eq!(candidate(root).key, vanilla.key);

    let other = instance("minecraft", FABRIC_PACK, "name=Opal");
    let fabric = candidate(other.path());
    assert_ne!(fabric.key, vanilla.key);
    assert_eq!(fabric.game, other.path().join("minecraft"));
    assert_eq!(fabric.memory, None);
    assert_eq!(fabric.version, "1.21.11");
    assert_eq!(fabric.loader, Loader::Fabric("0.16.14".into()));
}

#[test]
fn forge_uses_the_game_coordinate_not_a_cached_display_name() {
    let json = r#"{"formatVersion":1,"components":[
        {"cachedName":"LWJGL 3","cachedVersion":"3.3.1","cachedVolatile":true,
         "cachedConflicts":[{"uid":"org.lwjgl"}],"dependencyOnly":true,
         "uid":"org.lwjgl3","version":"3.3.1"},
        {"cachedName":"Forge","cachedVersion":"47.4.32","uid":"net.minecraftforge",
         "cachedRequires":[{"uid":"net.minecraft","equals":"1.20.1"}],"version":"47.4.32"},
        {"uid":"net.minecraft","version":"1.20.1","important":true,
         "cachedRequires":[{"uid":"org.lwjgl3","equals":"3.3.1","suggests":"3.3.1"}]}
    ]}"#;
    let dir = instance(
        "minecraft",
        json,
        "[General]\nInstanceType=OneSix\nname=Amber",
    );
    let found = candidate(dir.path());
    assert_eq!(found.version, "1.20.1");
    assert_eq!(found.loader, Loader::Forge("1.20.1-47.4.32".into()));
}

#[test]
fn quilt_accepts_intermediary_and_inactive_conflict_declarations() {
    let json = r#"{"components":[
        {"uid":"net.minecraft","version":"1.21.1"},
        {"uid":"net.fabricmc.intermediary","dependencyOnly":true,"version":"1.21.1"},
        {"uid":"org.quiltmc.quilt-loader","version":"0.29.2","disabled":false,
         "cachedRequires":[{"uid":"net.fabricmc.intermediary"}],
         "cachedConflicts":[{"uid":"net.fabricmc.fabric-loader"},{"uid":"net.minecraftforge"}]},
        {"uid":"org.lwjgl3","version":"3.3.3"}
    ],"formatVersion":1}"#;
    assert_eq!(
        components(json).unwrap(),
        ("1.21.1".into(), Loader::Quilt("0.29.2".into()))
    );
}

#[test]
fn neoforge_keeps_release_and_beta_versions_verbatim() {
    for (game, version) in [
        ("1.21.1", "21.1.231"),
        ("26.3", "26.3.0.119"),
        ("26.4.1", "26.4.1.7-beta"),
    ] {
        let json = format!(
            r#"{{"formatVersion":1,"components":[
            {{"uid":"net.neoforged","version":"{version}","cachedRequires":[{{"uid":"net.minecraft","equals":"{game}"}}]}},
            {{"uid":"net.minecraft","version":"{game}"}}
        ]}}"#
        );
        assert_eq!(
            components(&json).unwrap(),
            (game.into(), Loader::NeoForge(version.into()))
        );
    }
}

#[test]
fn rejects_invalid_shapes_versions_and_embedded_patches() {
    for json in [
        r#"{}"#,
        r#"{"components":[]}"#,
        r#"[1,[{"uid":"net.minecraft","version":"1.21.11"}]]"#,
        r#"{"components":[["net.minecraft","1.21.11"]]}"#,
        r#"{"components":[{"uid":"net.minecraft","version":"../1.21.11"}]}"#,
        r#"{"components":[{"uid":"net.minecraft","cachedVersion":"1.21.11"}]}"#,
        r#"{"components":[{"uid":"net.minecraft","version":"1.21.1","version":"1.21.11"}]}"#,
        r#"{"components":[{"uid":"net.minecraft","version":"1.21.11","libraries":[]}]}"#,
        r#"{"components":[{"uid":"net.minecraft","version":"1.21.11","+libraries":[]}]}"#,
        r#"{"components":[{"uid":"net.minecraft","version":"1.21.11","disabled":true}]}"#,
        r#"{"components":[{"uid":"net.minecraft","version":"1.21.11","custom":true}]}"#,
        r#"{"patches":[],"components":[{"uid":"net.minecraft","version":"1.21.11"}]}"#,
        r#"{"formatVersion":null,"components":[{"uid":"net.minecraft","version":"1.21.11"}]}"#,
        r#"{"formatVersion":2,"components":[{"uid":"net.minecraft","version":"1.21.11"}]}"#,
    ] {
        assert!(components(json).is_err(), "{json}");
    }
}

#[test]
fn rejects_invalid_or_ambiguous_components() {
    for extra in [
        r#"{"uid":"net.minecraft","version":"1.21.11"}"#,
        r#"{"uid":"net.fabricmc.intermediary"}"#,
        r#"{"uid":"net.fabricmc.fabric-loader"}"#,
        r#"{"uid":"net.fabricmc.fabric-loader","version":"../0.16.14"}"#,
        r#"{"uid":"net.fabricmc.fabric-loader","version":"0.16.14","disabled":true}"#,
        r#"{"uid":"net.minecraftforge","version":"1.21.11-47.4.32"}"#,
        r#"{"uid":"net.neoforged","version":"21.11.2-beta/other"}"#,
        r#"{"uid":"org.quiltmc.quilt-loader","version":"latest"}"#,
        r#"{"uid":"customjar","version":"1"}"#,
        r#"{"uid":"org.lwjgl3","version":"../3.3.3"}"#,
        r#"{"uid":"org.lwjgl3"},{"uid":"org.lwjgl3"}"#,
        r#"{"uid":"net.fabricmc.fabric-loader","version":"0.16.14"},{"uid":"net.fabricmc.fabric-loader","version":"0.16.15"}"#,
        r#"{"uid":"net.fabricmc.fabric-loader","version":"0.16.14"},{"uid":"net.fabricmc.intermediary"},{"uid":"net.fabricmc.intermediary"}"#,
        r#"{"uid":"net.fabricmc.fabric-loader","version":"0.16.14"},{"uid":"net.fabricmc.intermediary","version":"1.21.1"}"#,
        r#"{"uid":"net.fabricmc.intermediary"},{"uid":"net.neoforged","version":"21.11.42"}"#,
        r#"{"uid":"net.neoforged","version":"21.11.42","cachedRequires":[{"uid":"net.minecraft","equals":"1.21.1"}]}"#,
        r#"{"uid":"net.neoforged","version":"21.11.42","cachedConflicts":[{"uid":"net.minecraft"}]}"#,
        r#"{"uid":"net.neoforged","version":"21.11.42","cachedVersion":"21.11.43"}"#,
        r#"{"uid":"net.neoforged","version":"21.11.42","cachedRequires":[["net.minecraft"]]}"#,
        r#"{"uid":"net.neoforged","version":"21.11.42","cachedRequires":[{"uid":"custom"}]}"#,
        r#"{"uid":"net.neoforged","version":"21.11.42","dependencyOnly":true}"#,
    ] {
        let json =
            format!(r#"{{"components":[{{"uid":"net.minecraft","version":"1.21.11"}},{extra}]}}"#);
        assert!(components(&json).is_err(), "{extra}");
    }
}

#[test]
fn no_pair_of_loaders_can_win_by_order() {
    let loaders = [
        r#"{"uid":"net.fabricmc.fabric-loader","version":"0.16.14"}"#,
        r#"{"uid":"org.quiltmc.quilt-loader","version":"0.29.2"}"#,
        r#"{"uid":"net.minecraftforge","version":"47.4.32"}"#,
        r#"{"uid":"net.neoforged","version":"20.4.100"}"#,
    ];
    for first in loaders {
        for second in loaders {
            let json = format!(
                r#"{{"components":[{first},{{"uid":"net.minecraft","version":"1.20.1"}},{second}]}}"#
            );
            assert!(components(&json).is_err(), "{json}");
        }
    }
}

#[test]
fn only_general_instance_settings_apply() {
    let cfg = "\u{feff}[Other]\nname=Other\nMaxMemAlloc=1024\n[General]\nname=Miner = 1\nOverrideMemory=true\nMaxMemAlloc=8192\nJavaPath=ignored\nPreLaunchCommand=ignored\n[Other]\nInstanceType=Legacy";
    assert_eq!(settings(cfg).unwrap(), ("Miner = 1".into(), Some(8192)));
    for (max, memory) in [
        ("1023", None),
        ("1024", Some(1024)),
        ("32768", Some(32768)),
        ("32769", None),
        ("invalid", None),
    ] {
        let cfg = format!("name=Opal\nOverrideMemory=true\nMaxMemAlloc={max}");
        assert_eq!(settings(&cfg).unwrap().1, memory);
    }
    for cfg in [
        "name=Opal\nOverrideMemory=false\nMaxMemAlloc=4096",
        "name=Opal\n[Other]\nOverrideMemory=true\nMaxMemAlloc=4096",
    ] {
        assert_eq!(settings(cfg).unwrap().1, None);
    }
    for cfg in [
        "[Other]\nname=Opal",
        "name=Opal\nname=Other",
        "name=Opal\nInstanceType=Legacy",
        "name=Opal\nUseLatestMinecraftVersion=true",
        "name=Opal\nMaxMemAlloc=4096\nMaxMemAlloc=8192",
    ] {
        assert!(settings(cfg).is_err(), "{cfg}");
    }
}

#[test]
fn rejects_alternate_library_builds_but_not_inactive_preferences() {
    let cfg = "name=Opal\nUseNativeGLFW=true";
    assert_eq!(settings(cfg).unwrap().0, "Opal");
    assert!(settings(&format!("{cfg}\nOverrideNativeWorkarounds=true")).is_err());
    let pack = r#"{"components":[
        {"uid":"net.minecraft","version":"26.4.1","cachedRequires":[{"uid":"org.lwjgl3","suggests":"3.4.3-mojang"}]},
        {"uid":"org.lwjgl3","version":"3.4.3-mojang"}
    ]}"#;
    assert_eq!(components(pack).unwrap().1, Loader::Vanilla);
    assert!(components(&pack.replacen("3.4.3-mojang", "3.3.1", 1)).is_err());
}

#[test]
fn enforces_the_parent_metadata_limit() {
    let dir = instance("minecraft", VANILLA, "name=Opal\n");
    let root = dir.path();
    let file = File::options()
        .write(true)
        .open(root.join("instance.cfg"))
        .unwrap();
    file.set_len(4 * 1024 * 1024).unwrap();
    assert_eq!(candidate(root).name, "Opal");
    file.set_len(4 * 1024 * 1024 + 1).unwrap();
    assert!(candidates(root).is_err());
}

#[test]
fn requires_the_pack_config_and_exactly_one_game_directory() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("minecraft")).unwrap();
    fs::write(root.join("instance.cfg"), "name=Only a directory").unwrap();
    assert!(candidates(root).unwrap().is_empty());
    fs::write(root.join("mmc-pack.json"), VANILLA).unwrap();
    fs::create_dir(root.join(".minecraft")).unwrap();
    assert!(candidates(root).is_err());
    fs::remove_dir(root.join("minecraft")).unwrap();
    fs::remove_dir(root.join(".minecraft")).unwrap();
    assert!(candidates(root).is_err());
    fs::write(root.join("minecraft"), "not a directory").unwrap();
    assert!(candidates(root).is_err());
    fs::remove_file(root.join("minecraft")).unwrap();
    fs::create_dir(root.join("minecraft")).unwrap();
    fs::remove_file(root.join("instance.cfg")).unwrap();
    assert!(candidates(root).is_err());
}

#[test]
fn local_patches_libraries_and_jar_mods_never_fall_back_to_vanilla() {
    let dir = instance("minecraft", VANILLA, "name=Opal");
    let root = dir.path();
    for (folder, file) in [
        ("patches", "net.minecraft.json"),
        ("libraries", "custom.jar"),
        ("jarmods", "addon.jar"),
        ("instMods", "mod.zip"),
    ] {
        let path = root.join(folder);
        fs::create_dir(&path).unwrap();
        assert_eq!(candidate(root).loader, Loader::Vanilla);
        fs::write(path.join(file), b"custom").unwrap();
        assert!(candidates(root).is_err(), "{folder}");
        fs::remove_file(path.join(file)).unwrap();
    }
    for file in ["version.json", "custom.json"] {
        fs::write(root.join(file), b"{}").unwrap();
        assert!(candidates(root).is_err(), "{file}");
        fs::remove_file(root.join(file)).unwrap();
    }
}

#[cfg(unix)]
#[test]
fn rejects_linked_descriptors_source_game_overrides_and_dangling_alternatives() {
    use std::os::unix::fs::symlink;
    let dir = instance("minecraft", VANILLA, "name=Opal");
    let root = dir.path();
    let other = tempfile::tempdir().unwrap();
    let link = other.path().join("linked");
    symlink(root, &link).unwrap();
    assert!(candidates(&link).is_err());
    for file in ["mmc-pack.json", "instance.cfg", "minecraft"] {
        let path = root.join(file);
        let target = other.path().join(file);
        fs::rename(&path, &target).unwrap();
        symlink(&target, &path).unwrap();
        assert!(candidates(root).is_err(), "{file}");
        fs::remove_file(&path).unwrap();
        fs::rename(&target, &path).unwrap();
    }
    for file in ["patches", "libraries", "jarmods", ".minecraft"] {
        let path = root.join(file);
        symlink(other.path().join("absent"), &path).unwrap();
        assert!(candidates(root).is_err(), "{file}");
        fs::remove_file(path).unwrap();
    }
    fs::hard_link(root.join("mmc-pack.json"), other.path().join("copy")).unwrap();
    assert!(candidates(root).is_err());
}
