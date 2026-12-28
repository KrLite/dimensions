use super::*;
use serde_json::{Value, json};
use tempfile::tempdir;

fn profile() -> Value {
    json!({
        "uuid": "aafb778f-8603-4c6f-a4f9-9a6894758aa1",
        "install_stage": "installed",
        "path": "Original",
        "metadata": {"name": "雪原", "game_version": "1.20.1", "loader": "vanilla"},
        "projects": {},
        "fullscreen": null,
        "modrinth_update_version": null
    })
}

fn detect(dir: &Path, profile: &Value) -> io::Result<Vec<Candidate>> {
    fs::write(dir.join("profile.json"), profile.to_string()).unwrap();
    candidates(dir)
}

#[test]
fn selected_profile_is_the_game_and_only_local_descriptor_is_reviewed() {
    let dir = tempdir().unwrap();
    let other = tempdir().unwrap();
    let mut data = profile();
    data["path"] = json!("../other");
    data["java"] = json!({"extra_arguments": ["-Xmx8192M"]});
    data["hooks"] = json!({"pre_launch": "ignored"});
    data["projects"] = json!({"mods/example.jar": {"metadata": {"type": "unknown"}}});
    let rows = detect(dir.path(), &data).unwrap();
    let [row] = rows.as_slice() else {
        panic!("expected exactly one profile");
    };
    assert_eq!(row.game, dir.path());
    assert_eq!(row.descriptors, [dir.path().join("profile.json")]);
    assert_eq!(row.name, "雪原");
    assert_eq!(row.version, "1.20.1");
    assert_eq!(row.loader, Loader::Vanilla);
    assert_eq!(row.memory, None);
    assert!(!row.shared);
    assert!(row.format.contains("Modrinth"));
    data["metadata"]["name"] = json!("Renamed");
    data["memory"] = json!({"maximum": 4096});
    let changed = detect(dir.path(), &data).unwrap();
    assert_eq!(changed[0].key, row.key);
    assert_eq!(changed[0].memory, Some(4096));
    assert_ne!(detect(other.path(), &data).unwrap()[0].key, row.key);
}

#[test]
fn resolved_v0_loader_ids_are_preserved() {
    let dir = tempdir().unwrap();
    let mut data = profile();
    for (kind, expected) in [
        ("fabric", Loader::Fabric("0.15.11".into())),
        ("quilt", Loader::Quilt("0.26.3".into())),
        ("forge", Loader::Forge("1.20.1-47.2.0".into())),
    ] {
        data["metadata"]["loader"] = json!(kind);
        data["metadata"]["loader_version"] = json!({"id": expected.version(), "stable": true});
        assert_eq!(detect(dir.path(), &data).unwrap()[0].loader, expected);
    }
}

#[test]
fn does_not_infer_from_a_parent_folder_mods_database_or_pack_index() {
    let dir = tempdir().unwrap();
    let child = dir.path().join("Fabric 1.20.1");
    fs::create_dir(&child).unwrap();
    detect(&child, &profile()).unwrap();
    fs::create_dir(dir.path().join("mods")).unwrap();
    fs::create_dir(dir.path().join("app.db")).unwrap();
    fs::write(
        dir.path().join("modrinth.index.json"),
        r#"{"formatVersion":1,"game":"minecraft","versionId":"1","name":"Pack","files":[],"dependencies":{"minecraft":"1.20.1"}}"#,
    )
    .unwrap();
    assert!(candidates(dir.path()).unwrap().is_empty());
}

#[test]
fn rejects_unresolved_conflicting_or_unsupported_loaders() {
    let dir = tempdir().unwrap();
    let mut data = profile();
    for (loader, version) in [
        ("fabric", Value::Null),
        ("fabric", json!("0.15.11")),
        ("fabric", json!(["0.15.11"])),
        ("fabric", json!({"id": "latest"})),
        ("fabric", json!({"id": "../0.15.11"})),
        ("quilt", json!({"id": "stable"})),
        ("vanilla", json!({"id": "0.15.11"})),
        ("forge", json!({"id": "1.20.4-49.0.3"})),
        ("forge", json!({"id": "47.2.0"})),
        ("neoforge", json!({"id": "1.20.1-47.1.5"})),
        ("custom", Value::Null),
    ] {
        data["metadata"]["loader"] = json!(loader);
        data["metadata"]["loader_version"] = version;
        assert!(detect(dir.path(), &data).is_err(), "{loader}");
    }
}

#[test]
fn requires_an_unambiguous_installed_profile() {
    let dir = tempdir().unwrap();
    for (field, value) in [
        ("/install_stage", json!("pack_installing")),
        ("/install_stage", json!("not_installed")),
        ("/projects", json!([])),
        ("/metadata/name", json!("  ")),
        ("/metadata/game_version", json!("latest")),
        ("/metadata", json!(["Example", "1.20.1", "vanilla", null])),
    ] {
        let mut data = profile();
        *data.pointer_mut(field).unwrap() = value;
        assert!(detect(dir.path(), &data).is_err(), "{field}");
    }
    let mut data = profile();
    data["metadata"].as_object_mut().unwrap().remove("loader");
    assert!(detect(dir.path(), &data).is_err());
    fs::write(
        dir.path().join("profile.json"),
        r#"{"install_stage":"installed","projects":{},"metadata":{"name":"Test","game_version":"1.20.1","loader":"quilt","loader":"vanilla"}}"#,
    )
    .unwrap();
    assert!(candidates(dir.path()).is_err());
}

#[test]
fn metadata_size_and_memory_limits_are_inclusive() {
    let dir = tempdir().unwrap();
    let mut data = profile();
    for (mb, expected) in [
        (1023, None),
        (1024, Some(1024)),
        (32768, Some(32768)),
        (32769, None),
    ] {
        data["memory"] = json!({"maximum": mb});
        assert_eq!(detect(dir.path(), &data).unwrap()[0].memory, expected);
    }
    let path = dir.path().join("profile.json");
    let mut bytes = data.to_string().into_bytes();
    bytes.resize(4 * 1024 * 1024, b' ');
    fs::write(&path, &bytes).unwrap();
    assert_eq!(candidates(dir.path()).unwrap()[0].name, "雪原");
    bytes.push(b' ');
    fs::write(path, bytes).unwrap();
    assert!(candidates(dir.path()).is_err());
}

#[cfg(unix)]
#[test]
fn refuses_linked_profile_or_descriptor() {
    use std::os::unix::fs::symlink;

    let dir = tempdir().unwrap();
    let other = tempdir().unwrap();
    detect(other.path(), &profile()).unwrap();
    let folder = dir.path().join("link");
    symlink(other.path(), &folder).unwrap();
    assert!(candidates(&folder).is_err());
    let original = other.path().join("profile.json");
    let path = dir.path().join("profile.json");
    symlink(&original, &path).unwrap();
    assert!(candidates(dir.path()).is_err());
    fs::remove_file(&path).unwrap();
    fs::hard_link(original, path).unwrap();
    assert!(candidates(dir.path()).is_err());
}
