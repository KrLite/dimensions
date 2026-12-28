use super::*;

fn instance(path: &Path) {
    fs::create_dir_all(path.join("minecraft/saves/World")).unwrap();
    fs::write(path.join("minecraft/saves/World/level.dat"), "original").unwrap();
    fs::write(path.join("instance.cfg"), "[General]\nname=Demo\n").unwrap();
    fs::write(
        path.join("mmc-pack.json"),
        r#"{"formatVersion":1,"components":[{"uid":"net.minecraft","version":"26.3"}]}"#,
    )
    .unwrap();
}

#[test]
fn ambiguous_sources_and_changed_selection_are_never_auto_imported() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let source = root.join("external");
    instance(&source);
    let original = profiles(&source).unwrap().pop().unwrap();
    assert!(!original.shared && !original.can_reuse);
    let review = inspect_profile(&source, &original.key).unwrap();
    assert!(
        import_selected(
            &root.join("app"),
            &source,
            "Copy".into(),
            &review.fingerprint,
            true
        )
        .is_err()
    );
    assert!(!root.join("app").exists());
    fs::write(source.join("instance.cfg"), "name=Changed and replaced").unwrap();
    assert!(inspect_profile(&source, &original.key).is_err());
    assert!(
        import(
            &root.join("app"),
            &source,
            "Copy".into(),
            &review.fingerprint
        )
        .is_err()
    );
    fs::write(source.join("launcher_profiles.json"), "{}").unwrap();
    assert!(profiles(&source).unwrap_err().contains("Ambiguous"));
    assert!(!root.join("app").exists());
}

#[test]
fn mixed_mmc_and_local_markers_are_never_resolved_by_precedence() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("1.20.1");
    instance(&source);
    fs::create_dir_all(source.join("PCL")).unwrap();
    fs::write(source.join("PCL/Setup.ini"), "VersionArgumentIndieV2:True").unwrap();
    fs::write(source.join("1.20.1.json"), serde_json::json!({
        "id":"1.20.1", "mainClass":"net.minecraft.client.main.Main",
        "downloads":{"client":{"sha1":"0c3ec587af28e5a785c0b4a7b8a30f9a8f78f838","size":23028853}},
        "libraries":[{"name":"com.mojang:brigadier:1.1.8"}]
    }).to_string()).unwrap();
    assert!(profiles(&source).unwrap_err().contains("Ambiguous"));
}

#[test]
fn loader_pin_must_be_usable_before_reviewing_an_instance() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("external");
    instance(&source);
    let pack = source.join("mmc-pack.json");
    for (game, loader, version) in [
        ("1.21.11", "net.fabricmc.fabric-loader", "0.16.14"),
        ("1.20.1", "net.minecraftforge", "47.99.99"),
        ("1.21.1", "net.neoforged", "21.1.231"),
    ] {
        fs::write(&pack, serde_json::json!({"components":[{"uid":"net.minecraft","version":game},{"uid":loader,"version":version}]}).to_string()).unwrap();
        assert!(profiles(&source).is_err());
    }
}

#[test]
fn overlap_is_rejected_before_initializing_the_destination() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("external");
    instance(&source);
    let dest = source.join("minecraft/sub/missing");
    let fingerprint = inspect(&source).unwrap().fingerprint;
    assert!(validate_destination(&dest, &source).is_err());
    assert!(import(&dest, &source, "Copy".into(), &fingerprint).is_err());
    assert!(!source.join("minecraft/sub").exists());
    assert!(import(tmp.path(), &source, "Copy".into(), &fingerprint).is_err());
    assert!(!tmp.path().join("instances").exists());
}

#[test]
fn source_switch_during_preparation_drops_staging_and_never_modifies_input() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("external");
    let root = tmp.path().join("app");
    instance(&source);
    let fingerprint = inspect(&source).unwrap().fingerprint;
    let failed = import_with(
        &root,
        &source,
        "Copy".into(),
        &fingerprint,
        false,
        |_, _, _| {
            fs::write(source.join("instance.cfg"), "name=Profile changed").unwrap();
            Ok(())
        },
    );
    assert!(failed.is_err());
    assert!(library::list(&root.join("instances")).unwrap().is_empty());
    assert_eq!(fs::read_dir(root.join("games")).unwrap().count(), 0);
    assert_eq!(
        fs::read_to_string(source.join("minecraft/saves/World/level.dat")).unwrap(),
        "original"
    );
}

#[test]
fn nested_launchers_are_not_silently_copied_as_world_data() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("external");
    instance(&source);
    let game = source.join("minecraft");
    fs::create_dir_all(game.join("config")).unwrap();
    fs::write(game.join("config/reauth-client.json"), "do not import").unwrap();
    assert_eq!(inspect(&source).unwrap().files, 1);
    let account = game.join("saves/World/launcher_accounts.json");
    fs::write(&account, "do not import").unwrap();
    assert!(inspect(&source).is_err());
    assert!(account.is_file());
}

#[test]
fn importing_does_not_copy_launcher_or_account_material() {
    let tmp = tempfile::tempdir().unwrap();
    let source = tmp.path().join("external");
    let root = tmp.path().join("app");
    instance(&source);
    let game = source.join("minecraft");
    for file in [
        "accounts.json",
        "launcher_accounts.json",
        "usercache.json",
        "authlib-injector.json",
        "launcher_profiles.json",
        "config/oauth/data.json",
        "config/example/auth.json",
        "config/token.json",
        "config/ias.json",
        "config/reauth/settings.json",
        "config/accounts.json",
        "profilekeys/identity.pem",
        "logs/latest.log",
        "versions/26.3/26.3.jar",
    ] {
        let path = game.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "private input").unwrap();
    }
    fs::write(game.join("options.txt"), "music:0.0").unwrap();
    let reviewed = inspect(&source).unwrap();
    assert_eq!(reviewed.files, 2);
    let row = import(&root, &source, "Copy".into(), &reviewed.fingerprint).unwrap();
    let copied = root.join("games").join(row.id);
    assert_eq!(
        fs::read_to_string(copied.join("options.txt")).unwrap(),
        "music:0.0"
    );
    assert!(!copied.join("launcher_accounts.json").exists());
    assert!(!copied.join("config/example/auth.json").exists());
    fs::write(copied.join("saves/World/level.dat"), "new").unwrap();
    assert_eq!(
        fs::read_to_string(game.join("saves/World/level.dat")).unwrap(),
        "original"
    );
}
