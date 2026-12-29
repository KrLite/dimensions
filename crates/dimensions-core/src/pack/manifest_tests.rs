use super::*;
use serde_json::{Value, json};
use zip::{ZipWriter, write::SimpleFileOptions};

fn index() -> Value {
    json!({
        "manifestType": "minecraftModpack", "manifestVersion": 1,
        "name": " Snow ", "version": "1.0", "overrides": "custom",
        "minecraft": {"version": "1.21.1", "modLoaders":[{"id":"fabric-0.19.0","primary":true}]},
        "files":[{"projectID":7, "fileID":20, "required":true}]
    })
}

fn archive(value: Value, entries: &[&str]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default();
    for name in entries {
        if name.ends_with('/') {
            zip.add_directory(*name, options).unwrap();
        } else {
            zip.start_file(*name, options).unwrap();
            zip.write_all(b"config").unwrap();
        }
    }
    zip.start_file(manifest::INDEX, options).unwrap();
    serde_json::to_writer(&mut zip, &value).unwrap();
    zip.finish().unwrap().into_inner()
}

#[test]
fn offline_review_preserves_pins_and_installs_only_declared_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("pack.zip");
    let mut value = index();
    value["files"][0]["required"] = json!(false);
    let bytes = archive(
        value,
        &[
            "custom/config/one",
            "overrides/config/two",
            "client-overrides/config/three",
        ],
    );
    fs::write(&path, &bytes).unwrap();
    let review = inspect(&path).unwrap();
    assert_eq!(review.name, "Snow");
    assert_eq!(review.version, "1.21.1");
    assert_eq!(review.loader, Loader::Fabric("0.19.0".into()));
    assert_eq!(review.optional, ["CurseForge 7/20"]);
    assert!(review.required.is_empty());
    assert_eq!(review.overrides, ["config/one"]);
    crate::preferences::save(
        dir.path(),
        crate::preferences::Preferences {
            memory_mb: 6144,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(review.digest, format!("{:x}", Sha256::digest(&bytes)));
    let row = install_with(
        dir.path(),
        (&path, &review.digest),
        Creation::new(review.name, Some("emerald".into()), Some(" Snow ".into())).unwrap(),
        vec![],
        &AtomicBool::new(false),
        &|_| {},
        |_, game, loader| {
            assert_eq!(game, review.version);
            assert_eq!(loader, &review.loader);
            Ok(())
        },
    )
    .unwrap();
    let game = dir.path().join("games").join(&row.id);
    assert_eq!(row.icon.as_deref(), Some("emerald"));
    assert_eq!(row.group, "Snow");
    assert_eq!(row.memory_mb, 6144);
    assert_eq!(library::list(&dir.path().join("instances")).unwrap(), [row]);
    assert_eq!(fs::read(game.join("config/one")).unwrap(), b"config");
    assert!(!game.join("config/two").exists());
    assert!(!game.join("config/three").exists());
    assert!(!game.join("mods").exists());
}

#[test]
fn rejects_wrong_pack_invalid_pins_multiple_indexes_and_unsafe_layers() {
    for (pointer, bad) in [
        ("/manifestType", json!("minecraftWorld")),
        ("/manifestVersion", json!(2)),
        ("/minecraft/version", json!("../1.21.1")),
        ("/minecraft/modLoaders/0/id", json!("forge-../escape")),
        ("/minecraft/modLoaders/0/primary", json!(false)),
        ("/overrides", json!("../custom")),
        ("/overrides", json!("")),
        ("/files/0/fileID", json!(0)),
        ("/files/0/projectID", json!(-1)),
        ("/files", json!([index()["files"][0], index()["files"][0]])),
    ] {
        let mut value = index();
        *value.pointer_mut(pointer).unwrap() = bad;
        assert!(check_curseforge(&archive(value, &[])).is_err(), "{pointer}");
    }
    for entry in [
        INDEX,
        "custom/../bad",
        "custom/mods/other.txt",
        "custom/tmp/file",
        "custom/Config/other",
    ] {
        assert!(
            check_curseforge(&archive(index(), &["custom/config/item", entry])).is_err(),
            "{entry}"
        );
    }
}

#[test]
fn forge_coordinates_include_the_game_version() {
    let mut value = index();
    value["minecraft"]["version"] = json!("1.20.1");
    value["minecraft"]["modLoaders"][0]["id"] = json!("forge-47.4.32");
    let bytes = archive(value, &[]);
    let (plan, _) = plan(&bytes, &AtomicBool::new(false)).unwrap();
    assert_eq!(plan.loader, Loader::Forge("1.20.1-47.4.32".into()));
}

fn publish(root: &Path, entries: &[&str], request: &payload::Get<'_>) -> io::Result<Instance> {
    let cancel = AtomicBool::new(false);
    let bytes = archive(index(), entries);
    let (plan, Files::CurseForge { files, .. }) = plan(&bytes, &cancel)? else {
        panic!("wrong format")
    };
    let downloads = curseforge::tests::resolve_mod(&files);
    plan.publish(
        root,
        Creation::new("Snow".into(), None, None).unwrap(),
        (downloads, request),
        &cancel,
        &|progress| {
            assert!(progress.done <= progress.total);
            assert!(library::list(&root.join("instances")).unwrap().is_empty());
        },
        |_, _, _| Ok(()),
    )
}

#[test]
fn override_cannot_shadow_or_alias_an_authorized_download() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("data");
    for name in [
        "custom/mods/A.jar",
        "custom/mods/a.jar",
        "custom/mods/A.jar/",
    ] {
        assert!(publish(&root, &[name], &|_| panic!("should not download")).is_err());
        assert!(!root.exists());
    }
}

#[test]
fn download_failure_rolls_back_and_verified_files_publish_with_overrides() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let run = |data: &[u8]| {
        publish(root, &["custom/options.txt"], &|_| {
            Ok(Body::builder().data(data))
        })
    };
    for data in ["ab", "abcd", "abd"] {
        assert!(run(data.as_bytes()).is_err());
        for folder in ["instances", "games"] {
            assert!(fs::read_dir(root.join(folder)).unwrap().next().is_none());
        }
    }
    let row = run(b"abc").unwrap();
    let game = root.join("games").join(&row.id);
    assert_eq!(library::list(&root.join("instances")).unwrap(), [row]);
    assert_eq!(fs::read(game.join("mods/A.jar")).unwrap(), b"abc");
    assert_eq!(fs::read(game.join("options.txt")).unwrap(), b"config");
}
