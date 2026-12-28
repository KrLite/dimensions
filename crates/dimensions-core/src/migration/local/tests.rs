use super::*;
use serde_json::{Value, json};

const LEGACY: &str = r#"{"usesGlobal":false,"gameDirType":1}"#;
const CURRENT: &str = ".hmcl/config/instance-game-settings.json";
const PCL: &str = "PCL/Setup.ini";
const FABRIC: &str = "net.fabricmc.loader.impl.launch.knot.KnotClient";
const FORGE: &str = "cpw.mods.bootstraplauncher.BootstrapLauncher";

// Subset of Mojang's 1.20.1 profile. Launcher-specific fields are added below.
fn vanilla(id: &str) -> Value {
    json!({
        "id":id, "mainClass":"net.minecraft.client.main.Main",
        "downloads":{"client":{"sha1":"0c3ec587af28e5a785c0b4a7b8a30f9a8f78f838","size":23028853}},
        "libraries":[{"name":"com.mojang:brigadier:1.1.8"},{"name":"org.lwjgl:lwjgl:3.3.1:natives-linux"}]
    })
}

fn merged(id: &str, main: &str, libs: &[&str]) -> Value {
    let mut profile = vanilla(id);
    profile["clientVersion"] = json!("1.20.1");
    profile["mainClass"] = json!(main);
    profile["libraries"]
        .as_array_mut()
        .unwrap()
        .extend(libs.iter().map(|lib| json!({"name":lib})));
    profile
}

fn patches(id: &str) -> Value {
    let mut base = vanilla("game");
    base["version"] = json!("1.20.1");
    base["priority"] = json!(0);
    json!({"id":id, "root":true, "patches":[base]})
}

fn set(dir: &Path, path: &str, data: &str) {
    let file = dir.join(path);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, data).unwrap();
}

fn instance(tmp: &tempfile::TempDir, profile: Value) -> PathBuf {
    let id = profile["id"].as_str().unwrap();
    let dir = tmp.path().join("versions").join(id);
    set(&dir, &format!("{id}.json"), &profile.to_string());
    dir
}

fn only(dir: &Path) -> Candidate {
    let mut result = candidates(dir).unwrap();
    assert_eq!(result.len(), 1);
    result.pop().unwrap()
}

fn rejected(dir: &Path) {
    assert!(candidates(dir).unwrap().is_empty());
}

#[test]
fn hmcl_legacy_isolated_vanilla_uses_only_local_metadata() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = instance(&tmp, vanilla("1.20.1"));
    set(
        &dir,
        "hmclversion.cfg",
        r#"{"usesGlobal":false,"gameDirType":1,"autoMemory":false,"maxMemory":4096,"preLaunchCommand":"ignored","gameDir":"../other"}"#,
    );
    let candidate = only(&dir);
    assert_eq!(candidate.format, "HMCL");
    assert_eq!(candidate.game, dir);
    assert_eq!(candidate.name, "1.20.1");
    assert_eq!(candidate.version, "1.20.1");
    assert_eq!(candidate.loader, Loader::Vanilla);
    assert_eq!(candidate.memory, Some(4096));
    assert!(!candidate.shared);
    assert_eq!(
        candidate.descriptors,
        [dir.join("hmclversion.cfg"), dir.join("1.20.1.json")]
    );
    set(
        &dir,
        "hmclversion.cfg",
        r#"{"usesGlobal":false,"gameDirType":"VERSION_FOLDER","autoMemory":true,"maxMemory":8192}"#,
    );
    let updated = only(&dir);
    assert_eq!(updated.key, candidate.key);
    assert_eq!(updated.memory, None);
    rejected(dir.parent().unwrap());
}

#[test]
fn hmcl_current_overrides_legacy_and_receipt_prevents_revival() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = instance(&tmp, patches("游戏"));
    set(&dir, "hmclversion.cfg", LEGACY);
    set(
        &dir,
        ".hmcl/state/instance-game-settings.migration-receipt.json",
        "{}",
    );
    rejected(&dir);
    let mut cfg = json!({
        "$schema":"https://schemas.glavo.site/hmcl/instance-game-settings/1.0.1",
        "overrideProperties":[],"runningDirectory":"", "autoMemory":false,"maxMemory":3072
    });
    set(&dir, CURRENT, &cfg.to_string());
    rejected(&dir);
    cfg["overrideProperties"] = json!(["runningDirectory"]);
    set(&dir, CURRENT, &cfg.to_string());
    assert_eq!(only(&dir).memory, None);
    cfg["overrideProperties"] = json!(["runningDirectory", "autoMemory", "maxMemory"]);
    set(&dir, CURRENT, &cfg.to_string());
    let found = only(&dir);
    assert_eq!(found.memory, Some(3072));
    assert_eq!(
        found.descriptors,
        [dir.join(CURRENT), dir.join("游戏.json")]
    );
    cfg.as_object_mut().unwrap().remove("runningDirectory");
    set(&dir, CURRENT, &cfg.to_string());
    rejected(&dir);
    cfg["runningDirectory"] = json!("../external");
    set(&dir, CURRENT, &cfg.to_string());
    rejected(&dir);
    cfg["runningDirectory"] = json!("");
    cfg["$schema"] = json!("https://schemas.glavo.site/hmcl/instance-game-settings/2.0.0");
    set(&dir, CURRENT, &cfg.to_string());
    rejected(&dir);
}

#[test]
fn hmcl_pack_requires_real_configuration_not_a_marker() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = instance(&tmp, patches("Pack"));
    for invalid in [
        "",
        "{}",
        r#"{"type":"Other","name":"Pack","manifest":{"name":"Pack"},"overrides":[]}"#,
    ] {
        set(&dir, "modpack.cfg", invalid);
        rejected(&dir);
    }
    set(
        &dir,
        "modpack.cfg",
        r#"{"type":"HMCL","name":"Pack","manifest":{"name":"Pack","gameVersion":"1.20.1"},"overrides":[]}"#,
    );
    assert_eq!(
        only(&dir).descriptors,
        [dir.join("modpack.cfg"), dir.join("Pack.json")]
    );
}

#[test]
fn hmcl_embedded_forge_and_reconstructed_fabric_agree_with_patches() {
    let tmp = tempfile::tempdir().unwrap();
    let mut profile = patches("Test");
    profile["patches"].as_array_mut().unwrap().push(json!({
        "id":"forge", "version":"47.2.0", "priority":30000, "inheritsFrom":"1.20.1",
        "mainClass":FORGE, "libraries":[{"name":"net.minecraftforge:fmlloader:1.20.1-47.2.0"}]
    }));
    let dir = instance(&tmp, profile.clone());
    set(&dir, "hmclversion.cfg", LEGACY);
    assert_eq!(only(&dir).loader, Loader::Forge("1.20.1-47.2.0".into()));
    profile["patches"][1]["inheritsFrom"] = json!("1.21.1");
    set(&dir, "Test.json", &profile.to_string());
    rejected(&dir);
    let mut expanded = merged(
        "Test",
        FABRIC,
        &[
            "net.fabricmc:intermediary:1.20.1",
            "net.fabricmc:fabric-loader:0.16.14",
        ],
    );
    expanded["root"] = json!(true);
    expanded["jar"] = json!("Test");
    expanded["patches"] = patches("Test")["patches"].take();
    expanded["patches"].as_array_mut().unwrap().push(json!({
        "id":"fabric", "priority":30000, "version":"0.16.14", "mainClass":FABRIC,
        "libraries":[{"name":"net.fabricmc:intermediary:1.20.1"},{"name":"net.fabricmc:fabric-loader:0.16.14"}]
    }));
    set(&dir, "Test.json", &expanded.to_string());
    assert_eq!(only(&dir).loader, Loader::Fabric("0.16.14".into()));
    for (pointer, value) in [
        ("/root", json!(false)),
        ("/patches/1/version", json!("0.16.13")),
        ("/patches/1/id", json!("quilt")),
        ("/patches/0/id", json!("fabric")),
        ("/patches/1/priority", json!(-1)),
        ("/patches/0/version", json!("1.21.1")),
        ("/mainClass", json!(FORGE)),
        (
            "/libraries/3/name",
            json!("net.fabricmc:fabric-loader:0.16.13"),
        ),
    ] {
        let mut changed = expanded.clone();
        *changed.pointer_mut(pointer).unwrap() = value;
        set(&dir, "Test.json", &changed.to_string());
        rejected(&dir);
    }
    expanded["patches"]
        .as_array_mut()
        .unwrap()
        .push(json!({"id":"optifine","version":"HD_U"}));
    set(&dir, "Test.json", &expanded.to_string());
    rejected(&dir);
}

#[test]
fn pcl_merged_profiles_and_manual_ram() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = instance(
        &tmp,
        merged(
            "Custom",
            FABRIC,
            &[
                "net.fabricmc:intermediary:1.20.1",
                "net.fabricmc:fabric-loader:0.16.14",
            ],
        ),
    );
    set(
        &dir,
        PCL,
        "\u{feff}VersionArgumentIndie:2\r\nVersionArgumentIndieV2:True\r\nVersionRamType:1\r\nVersionRamCustom:17\r\nCustomInfo:ignored:info\r\n",
    );
    let found = only(&dir);
    assert_eq!(found.format, "PCL");
    assert_eq!(found.version, "1.20.1");
    assert_eq!(found.loader, Loader::Fabric("0.16.14".into()));
    assert_eq!(found.descriptors, [dir.join(PCL), dir.join("Custom.json")]);
    assert_eq!(found.memory, Some(4096));
    assert_eq!(found.game, dir);
    assert!(!found.shared);
    let profile = merged(
        "Forge",
        FORGE,
        &[
            "net.minecraftforge:fmlloader:1.20.1-47.2.0",
            "net.minecraftforge:fmlearlydisplay:1.20.1-47.2.0",
        ],
    );
    let forge = instance(&tmp, profile);
    set(
        &forge,
        PCL,
        "VersionArgumentIndie:1\nVersionRamType:2\nVersionRamCustom:17",
    );
    let found_forge = only(&forge);
    assert_ne!(found.key, found_forge.key);
    assert_eq!(found_forge.loader, Loader::Forge("1.20.1-47.2.0".into()));
    assert_eq!(found_forge.memory, None);
    for (step, memory) in [
        (7, 1024),
        (12, 1536),
        (13, 2048),
        (25, 8192),
        (26, 9216),
        (33, 16384),
        (34, 18432),
        (41, 32768),
    ] {
        set(
            &forge,
            PCL,
            &format!("VersionArgumentIndie:1\nVersionRamType:1\nVersionRamCustom:{step}"),
        );
        assert_eq!(only(&forge).memory, Some(memory));
    }
}

#[test]
fn unobfuscated_fabric_profile_does_not_need_intermediary() {
    let tmp = tempfile::tempdir().unwrap();
    let profile = json!({
        "id":"Modern", "clientVersion":"26.1", "mainClass":FABRIC,
        "downloads":{"client":{"sha1":"191771837687b766537a8c4607cb6fad79c533a1","size":38113398}},
        "libraries":[{"name":"com.mojang:brigadier:1.3.10"},{"name":"net.fabricmc:fabric-loader:0.19.2"}]
    });
    let dir = instance(&tmp, profile);
    set(&dir, PCL, "VersionArgumentIndieV2:True");
    let found = only(&dir);
    assert_eq!(found.version, "26.1");
    assert_eq!(found.loader, Loader::Fabric("0.19.2".into()));
}

#[test]
fn reject_shared_implicit_global_duplicate_and_mixed_launcher_settings() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = instance(&tmp, vanilla("1.20.1"));
    set(&dir, "mods/mod.jar", "");
    set(&dir, "saves/World/level.dat", "");
    rejected(&dir);
    for ini in [
        "VersionArgumentIndie:0",
        "VersionArgumentIndie:-1",
        "VersionArgumentIndie:2",
        "VersionArgumentIndie=1",
        "LaunchArgumentIndieV2:True",
        "VersionArgumentIndie:1\nVersionArgumentIndieV2:False",
        "VersionArgumentIndie:1\nVersionArgumentIndieV2:1",
        "VersionArgumentIndieV2:False\rVersionArgumentIndieV2:True",
        "VersionArgumentIndie:1\nVersionArgumentIndie:1",
    ] {
        set(&dir, PCL, ini);
        rejected(&dir);
    }
    set(&dir, PCL, "VersionArgumentIndieV2:True");
    set(&dir, ".pclignore", "");
    rejected(&dir);
    fs::remove_file(dir.join(".pclignore")).unwrap();
    set(&dir, "hmclversion.cfg", LEGACY);
    rejected(&dir);
    fs::remove_file(dir.join(PCL)).unwrap();
    for cfg in [
        r#"{"usesGlobal":true,"gameDirType":1}"#,
        r#"{"gameDirType":1}"#,
        r#"{"usesGlobal":false,"gameDirType":0}"#,
        r#"{"usesGlobal":false,"gameDirType":2}"#,
        r#"{"usesGlobal":false,"gameDirType":"1"}"#,
        r#"{"usesGlobal":false,"gameDirType":0,"gameDirType":1}"#,
    ] {
        set(&dir, "hmclversion.cfg", cfg);
        rejected(&dir);
    }
}

#[test]
fn no_sibling_lookup_or_directory_name_guessing() {
    let tmp = tempfile::tempdir().unwrap();
    instance(&tmp, vanilla("1.20.1"));
    let mut profile = merged(
        "Custom",
        FABRIC,
        &[
            "net.fabricmc:intermediary:1.20.1",
            "net.fabricmc:fabric-loader:0.16.14",
        ],
    );
    let dir = instance(&tmp, profile.clone());
    set(&dir, PCL, "VersionArgumentIndie:1");
    for parent in ["1.20.1", "Custom", "../external", "/absolute", "unknown"] {
        profile["inheritsFrom"] = json!(parent);
        set(&dir, "Custom.json", &profile.to_string());
        rejected(&dir);
    }
    profile.as_object_mut().unwrap().remove("inheritsFrom");
    profile["jar"] = json!("1.20.1");
    set(&dir, "Custom.json", &profile.to_string());
    rejected(&dir);
    set(&dir, "Custom.json", &vanilla("1.20.1").to_string());
    rejected(&dir);
    fs::rename(dir.join("Custom.json"), dir.join("1.20.1.json")).unwrap();
    rejected(&dir);
    let fake = instance(
        &tmp,
        json!({"id":"1.21.1", "mainClass":"net.minecraft.client.main.Main", "libraries":[]}),
    );
    set(&fake, "hmclversion.cfg", LEGACY);
    rejected(&fake);
    let shared = instance(&tmp, patches(".minecraft"));
    set(&shared, PCL, "VersionArgumentIndie:1");
    rejected(&shared);
}

#[test]
fn never_fall_back_to_vanilla_or_extract_versions_from_arguments() {
    let tmp = tempfile::tempdir().unwrap();
    for (main, libs) in [
        (FABRIC, vec!["net.fabricmc:fabric-loader:0.16.14"]),
        (
            FABRIC,
            vec![
                "net.fabricmc:intermediary:1.21.1",
                "net.fabricmc:fabric-loader:0.16.14",
            ],
        ),
        (
            FABRIC,
            vec![
                "net.fabricmc:intermediary:1.20.1",
                "net.fabricmc:fabric-loader:bad",
            ],
        ),
        (FORGE, vec!["net.minecraftforge:fmlloader:1.20.1-47.99.99"]),
        (
            FORGE,
            vec![
                "net.minecraftforge:forge:1.20.1-47.2.0",
                "net.minecraftforge:fmlloader:1.20.1-47.3.0",
            ],
        ),
        (
            FORGE,
            vec![
                "net.minecraftforge:forge:1.20.1-47.2.0",
                "net.fabricmc:fabric-loader:0.16.14",
            ],
        ),
        (FORGE, vec!["net.neoforged:forge:1.20.1-47.1.99"]),
        (
            "net.minecraft.client.main.Main",
            vec!["org.quiltmc:quilt-loader:0.25.0"],
        ),
        (
            "net.minecraft.client.main.Main",
            vec!["net.fabricmc:fabric-loader:0.16.14"],
        ),
        ("unrecognized.Main", vec![]),
        (FORGE, vec![]),
    ] {
        let mut profile = merged("Custom", main, &libs);
        profile["arguments"] = json!({"game":["--fml.forgeVersion", "47.2.0"]});
        let dir = instance(&tmp, profile);
        set(&dir, PCL, "VersionArgumentIndie:1");
        rejected(&dir);
    }
}

#[cfg(unix)]
#[test]
fn no_redirects_through_settings_directories_or_descriptors() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let dir = instance(&tmp, patches("Example"));
    for relative in ["PCL", ".hmcl", ".hmcl/config", "hmclversion.cfg"] {
        let path = dir.join(relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        symlink(tmp.path(), &path).unwrap();
        assert!(candidates(&dir).is_err());
        fs::remove_file(path).unwrap();
    }
    set(&dir, PCL, "VersionArgumentIndie:1");
    let json = dir.join("Example.json");
    let elsewhere = tmp.path().join("other.json");
    fs::rename(&json, &elsewhere).unwrap();
    symlink(&elsewhere, &json).unwrap();
    assert!(candidates(&dir).is_err());
    fs::remove_file(&json).unwrap();
    fs::hard_link(&elsewhere, &json).unwrap();
    assert!(candidates(&dir).is_err());
}

#[test]
fn descriptors_are_size_limited() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = instance(&tmp, vanilla("1.20.1"));
    set(&dir, "hmclversion.cfg", LEGACY);
    let path = dir.join("1.20.1.json");
    File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_len(4 * 1024 * 1024 + 1)
        .unwrap();
    assert!(candidates(&dir).is_err());
}
