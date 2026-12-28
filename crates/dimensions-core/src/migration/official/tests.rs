use super::*;
use serde_json::{Value, json};

const FABRIC: &str = "fabric-loader-0.16.10-1.21.1";
const QUILT: &str = "quilt-loader-0.30.2-26.3";

fn overlay(quilt: bool) -> Value {
    let (id, game, class, asm, mixin) = if quilt {
        (
            QUILT,
            "26.3",
            crate::quilt::MAIN,
            "9.10.1",
            "0.17.4+mixin.0.8.7",
        )
    } else {
        (
            FABRIC,
            "1.21.1",
            "net.fabricmc.loader.impl.launch.knot.KnotClient",
            "9.7.1",
            "0.15.4+mixin.0.8.7",
        )
    };
    let mut names = vec![format!("net.fabricmc:sponge-mixin:{mixin}")];
    for name in ["asm", "asm-analysis", "asm-commons", "asm-tree", "asm-util"] {
        names.push(format!("org.ow2.asm:{name}:{asm}"));
    }
    if quilt {
        names.extend(
            [
                "org.quiltmc:quilt-json5:1.0.4+final",
                "org.quiltmc:quilt-config:1.3.3",
                "org.quiltmc:quilt-loader:0.30.2",
            ]
            .map(String::from),
        );
    } else {
        names.extend(
            [
                "net.fabricmc:intermediary:1.21.1",
                "net.fabricmc:fabric-loader:0.16.10",
            ]
            .map(String::from),
        );
    }
    let libraries: Vec<_> = names
        .iter()
        .map(|name| {
            let url = if name.starts_with("org.quiltmc:") {
                "https://maven.quiltmc.org/repository/release/"
            } else {
                "https://maven.fabricmc.net/"
            };
            json!({"name":name,"url":url})
        })
        .collect();
    json!({
        "id":id, "inheritsFrom":game, "mainClass":class, "type":"release",
        "time":"2026-12-17T06:59:49+00:00", "releaseTime":"2026-09-15T11:23:02+00:00",
        "libraries":libraries, "arguments":{"game":[], "jvm":["-XX:+UnlockDiagnosticVMOptions", "-XX:-UseBASE64Intrinsics"]}
    })
}

fn install(root: &Path, id: &str, version: Value) -> PathBuf {
    let folder = root.join("versions").join(id);
    fs::create_dir_all(&folder).unwrap();
    let file = folder.join(format!("{id}.json"));
    fs::write(&file, version.to_string()).unwrap();
    file
}

fn profiles_at(root: &Path, profiles: Value) {
    fs::write(
        root.join(FILES[0]),
        json!({"profiles": profiles}).to_string(),
    )
    .unwrap();
}

fn rejected(root: &Path) {
    if let Ok(candidates) = candidates(root) {
        assert!(candidates.is_empty());
    }
}

#[test]
fn both_launchers_have_stable_private_keys_and_review_every_dependency() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let game = root.join("instances/生存");
    fs::create_dir_all(&game).unwrap();
    let fabric = install(root, FABRIC, overlay(false));
    let quilt = install(root, QUILT, overlay(true));
    let regular = root.join(FILES[0]);
    let store = root.join(FILES[1]);
    fs::write(&regular, json!({
        "authenticationDatabase":{"ignored":"not a profile"},"selectedUser":"ignored",
        "profiles":{"private@example.invalid":{"name":"  生存  ", "lastVersionId":FABRIC,
            "gameDir":"instances/生存", "type":"custom", "javaArgs":"-Xmx8G", "javaDir":"ignored"}}
    }).to_string()).unwrap();
    fs::write(
        &store,
        json!({"profiles":{"private@example.invalid":{"gameDir":game,"lastVersionId":QUILT}}})
            .to_string(),
    )
    .unwrap();
    let first = candidates(root).unwrap();
    assert_eq!(first.len(), 2);
    assert_eq!(first[0].name, "生存");
    assert_eq!(first[0].version, "1.21.1");
    assert_eq!(first[0].loader, Loader::Fabric("0.16.10".into()));
    assert_eq!(first[1].name, QUILT);
    assert_eq!(first[1].version, "26.3");
    assert_eq!(first[1].loader, Loader::Quilt("0.30.2".into()));
    assert_ne!(first[0].key, first[1].key);
    for (i, file) in [fabric, quilt].iter().enumerate() {
        let row = &first[i];
        assert!(row.shared);
        assert_eq!(row.game, game);
        assert_eq!(
            row.descriptors,
            [regular.clone(), store.clone(), file.clone()]
        );
        assert_eq!(row.memory, None);
        assert_eq!(row.format, "Minecraft Launcher");
        assert!(!row.key.contains("private"));
    }
    profiles_at(
        root,
        json!({"private@example.invalid":{"name":"Renamed", "lastVersionId":FABRIC}}),
    );
    let second = candidates(root).unwrap();
    assert_eq!(first[0].key, second[0].key);
    assert_eq!(first[1].key, second[1].key);
    assert_eq!(second[0].game, root);
    assert!(second[0].shared);
    assert!(!second[1].shared);
}

#[test]
fn never_promote_dynamic_or_account_backed_profiles() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    install(root, FABRIC, overlay(false));
    fs::create_dir(root.join("same")).unwrap();
    profiles_at(
        root,
        json!({
            "default":{"lastVersionId":FABRIC,"gameDir":""},
            "explicit":{"lastVersionId":FABRIC,"gameDir":root},
            "fixed":{"lastVersionId":FABRIC,"gameDir":"same"},
            "dynamic":{"lastVersionId":FABRIC,"type":"latest-snapshot","gameDir":"same"},
            "latest":{"lastVersionId":"latest-release"},
            "unselected":{"name":"no version"},
            "account":{"lastVersionId":FABRIC,"accessToken":"ignored"},
            "account2":{"lastVersionId":FABRIC,"playerUUID":"ignored"},
            "custom":{"lastVersionId":FABRIC,"classpath":["extra.jar"]}
        }),
    );
    let rows = candidates(root).unwrap();
    assert_eq!(rows.len(), 3);
    assert!(rows.iter().all(|row| row.shared));
    assert_eq!(rows.iter().filter(|row| row.game == root).count(), 2);
}

#[test]
fn malformed_ambiguous_or_oversized_profiles_never_select_a_winner() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    install(root, FABRIC, overlay(false));
    assert!(candidates(root).unwrap().is_empty());
    for data in [
        r#"{"profiles":[{"lastVersionId":"ID"}]}"#,
        r#"[{"a":{"lastVersionId":"ID"}}]"#,
        r#"{"profiles":{"a":{"lastVersionId":"ID"}},"profiles":{}}"#,
        r#"{"profiles":{"a":{"lastVersionId":"ID"},"a":{"lastVersionId":"ID"}}}"#,
        r#"{"profiles":{"a":{"lastVersionId":"ID","lastVersionId":"ID"}}}"#,
        r#"{"profiles":{"a":{"lastVersionId":"ID","gameDir":null}}}"#,
    ] {
        fs::write(root.join(FILES[0]), data.replace("ID", FABRIC)).unwrap();
        rejected(root);
    }
    profiles_at(
        root,
        json!({"a":{"lastVersionId":FABRIC,"icon":"x".repeat(4*1024*1024)}}),
    );
    rejected(root);
}

#[test]
fn custom_vanilla_and_replaced_parents_are_not_trusted() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    profiles_at(
        root,
        json!({"a":{"lastVersionId":"1.21.1"},"b":{"lastVersionId":FABRIC},"c":{"lastVersionId":"1.99.4"}}),
    );
    install(root, FABRIC, overlay(false));
    for id in ["1.21.1", "1.99.4"] {
        install(
            root,
            id,
            json!({"id":id,"type":"release","mainClass":"net.minecraft.client.main.Main",
            "libraries":[{"name":"example:extra:1"}],"downloads":{"client":{"url":"file:custom.jar"}}}),
        );
    }
    assert!(candidates(root).unwrap().is_empty());
}

#[test]
fn reject_inconsistent_or_extended_loader_metadata() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    profiles_at(root, json!({"a":{"lastVersionId":FABRIC}}));
    for (pointer, value) in [
        ("/id", json!(QUILT)),
        ("/inheritsFrom", json!("1.21")),
        ("/mainClass", json!(crate::quilt::MAIN)),
        ("/type", json!("custom")),
        ("/libraries/0/url", json!("file:/outside")),
        ("/libraries/1/name", json!("org.ow2.asm:asm-tree:9.7.1")),
        (
            "/libraries/6/name",
            json!("net.fabricmc:intermediary:1.20.1"),
        ),
        (
            "/libraries/7/name",
            json!("net.fabricmc:fabric-loader:0.16.11"),
        ),
        ("/arguments/jvm", json!(["-cp", "external.jar"])),
    ] {
        let mut version = overlay(false);
        *version.pointer_mut(pointer).unwrap() = value;
        install(root, FABRIC, version);
        assert!(candidates(root).unwrap().is_empty(), "{pointer}");
    }
    for extra in ["jar", "classpath", "account", "minecraftArguments"] {
        let mut version = overlay(false);
        version[extra] = json!("ignored");
        install(root, FABRIC, version);
        assert!(candidates(root).unwrap().is_empty(), "{extra}");
    }
    let mut mixed = overlay(false);
    mixed["libraries"].as_array_mut().unwrap().push(json!({"name":"org.quiltmc:quilt-loader:0.30.2","url":"https://maven.quiltmc.org/repository/release/"}));
    install(root, FABRIC, mixed);
    assert!(candidates(root).unwrap().is_empty());
}

#[test]
fn no_external_missing_or_traversing_directories() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("mc");
    let sibling = tmp.path().join("mc-other");
    fs::create_dir(&sibling).unwrap();
    install(&root, FABRIC, overlay(false));
    profiles_at(
        &root,
        json!({
            "absolute":{"lastVersionId":FABRIC,"gameDir":sibling},
            "relative":{"lastVersionId":FABRIC,"gameDir":"../mc-other"},
            "back":{"lastVersionId":FABRIC,"gameDir":"versions/../versions"},
            "missing":{"lastVersionId":FABRIC,"gameDir":"empty"},
            "version":{"lastVersionId":"../launcher_accounts"}
        }),
    );
    assert!(candidates(&root).unwrap().is_empty());
}

#[cfg(unix)]
#[test]
fn no_links_at_any_game_or_metadata_level_and_no_login_file_access() {
    use std::os::unix::fs::symlink;
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let file = install(root, FABRIC, overlay(false));
    symlink("missing", root.join("launcher_accounts.json")).unwrap();
    symlink("versions", root.join("linked")).unwrap();
    profiles_at(
        root,
        json!({"a":{"lastVersionId":FABRIC,"gameDir":format!("linked/{FABRIC}")}}),
    );
    rejected(root);
    profiles_at(root, json!({"a":{"lastVersionId":FABRIC}}));
    assert_eq!(candidates(root).unwrap().len(), 1);
    let other = root.join("other");
    for path in [
        file.clone(),
        file.parent().unwrap().to_owned(),
        root.join("versions"),
        root.join(FILES[0]),
    ] {
        fs::rename(&path, &other).unwrap();
        symlink(&other, &path).unwrap();
        rejected(root);
        fs::remove_file(&path).unwrap();
        fs::rename(&other, &path).unwrap();
    }
    fs::hard_link(file, other).unwrap();
    rejected(root);
}
