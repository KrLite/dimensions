use super::{META, Platform, parse_for};
use serde_json::{Value, json};
use std::path::Path;

const HASH: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

fn jar(group: &str, module: &str, suffix: &str) -> Value {
    let path = format!(
        "{}/{module}/3.2.2/{module}-3.2.2{suffix}.jar",
        group.replace('.', "/")
    );
    json!({"path":path, "url":format!("https://libraries.minecraft.net/{path}"), "sha1":HASH, "size":3})
}

fn fixture(id: &str, major: u32, component: &str, index: &str) -> Value {
    let mut libraries = Vec::new();
    for module in [
        "lwjgl",
        "lwjgl-jemalloc",
        "lwjgl-openal",
        "lwjgl-glfw",
        "lwjgl-stb",
        "lwjgl-opengl",
        "lwjgl-tinyfd",
        "text2speech",
        "java-objc-bridge",
    ] {
        let group = match module {
            "text2speech" => "com.mojang",
            "java-objc-bridge" => "ca.weblite",
            _ => "org.lwjgl",
        };
        let name = format!("{group}:{module}:3.2.2");
        let mut row = json!({"name":name, "downloads":{"artifact":jar(group,module,"")}});
        if module == "java-objc-bridge" {
            row["rules"] = json!([{"action":"allow", "os":{"name":"osx"}}]);
        }
        libraries.push(row.clone());
        if component == "java-runtime-gamma" {
            if group == "org.lwjgl" {
                for os in ["macos-arm64", "macos", "linux", "windows", "windows-arm64"] {
                    libraries.push(json!({
                        "name":format!("{name}:natives-{os}"),
                        "downloads":{"artifact":jar(group,module,&format!("-natives-{os}"))}
                    }));
                }
            }
            continue;
        }
        let targets: &[(&str, &str)] = match module {
            "text2speech" => &[("linux", "linux"), ("windows", "windows")],
            "java-objc-bridge" => &[("osx", "osx")],
            _ => &[("linux", "linux"), ("osx", "macos"), ("windows", "windows")],
        };
        for &(os, suffix) in targets {
            let classifier = format!("natives-{suffix}");
            row["natives"][os] = json!(classifier);
            row["downloads"]["classifiers"][classifier] =
                jar(group, module, &format!("-natives-{suffix}"));
        }
        row["extract"] = json!({"exclude":["META-INF/"]});
        libraries.push(row);
    }
    json!({
        "id":id,"type":"release","mainClass":"net.minecraft.client.main.Main","assets":index,
        "javaVersion":{"majorVersion":major,"component":component},
        "assetIndex":{"id":index,"sha1":HASH,"size":3,"url":format!("{META}/{HASH}/{index}.json")},
        "downloads":{"client":{"sha1":HASH,"size":3,"url":format!("https://piston-data.mojang.com/v1/objects/{HASH}/client.jar")}},
        "libraries": libraries
    })
}

#[test]
fn modern_java17_uses_only_matching_classpath_natives() {
    for (id, index) in [("1.20.1", "5"), ("1.19.2", "1.19")] {
        let doc = fixture(id, 17, "java-runtime-gamma", index);
        let bytes = serde_json::to_vec(&doc).unwrap();
        for (os, arch, suffix) in [
            ("linux", "x86_64", "linux"),
            ("macos", "aarch64", "macos-arm64"),
            ("windows", "aarch64", "windows-arm64"),
            ("windows", "x86_64", "windows"),
        ] {
            let (_, cp, natives) = parse_for(id, &bytes, Platform::new(os, arch).unwrap()).unwrap();
            assert!(natives.is_empty());
            let selected: Vec<_> = cp
                .iter()
                .filter(|file| file.url.contains("-natives-"))
                .collect();
            assert_eq!(selected.len(), 7);
            let end = format!("-natives-{suffix}.jar");
            assert!(selected.iter().all(|file| file.url.ends_with(&end)));
        }
        let mut missing = doc;
        missing["libraries"].as_array_mut().unwrap().remove(1);
        assert!(
            parse_for(
                id,
                &serde_json::to_vec(&missing).unwrap(),
                Platform::new("macos", "aarch64").unwrap()
            )
            .is_err()
        );
    }
}

#[test]
fn legacy_uses_dotted_index_and_separate_pinned_classifiers() {
    for (id, major, component, index) in [
        ("1.16.5", 8, "jre-legacy", "1.16"),
        ("1.18.2", 17, "java-runtime-beta", "1.18"),
    ] {
        let doc = fixture(id, major, component, index);
        let bytes = serde_json::to_vec(&doc).unwrap();
        for os in ["linux", "macos", "windows"] {
            let (assets, cp, natives) =
                parse_for(id, &bytes, Platform::new(os, "x86_64").unwrap()).unwrap();
            assert_eq!(
                assets.path,
                Path::new(&format!("assets/indexes/{index}.json"))
            );
            assert!(cp.iter().all(|f| !f.url.contains("-natives-")));
            assert_eq!(
                cp.iter()
                    .filter(|f| f.url.ends_with("/lwjgl-3.2.2.jar"))
                    .count(),
                1
            );
            assert_eq!(
                cp.last().unwrap().path,
                Path::new(&format!("versions/{id}/{id}.jar"))
            );
            assert_eq!(natives.len(), 8);
            assert!(natives[0].url.ends_with(&format!("-natives-{os}.jar")));
            let suffix = if os == "macos" { "osx" } else { os };
            assert!(
                natives
                    .last()
                    .unwrap()
                    .url
                    .ends_with(&format!("-natives-{suffix}.jar"))
            );
        }
        for os in ["macos", "windows"] {
            assert!(parse_for(id, &bytes, Platform::new(os, "aarch64").unwrap()).is_err());
        }
    }
}

#[test]
fn refuses_legacy_pin_mismatch_untrusted_paths_and_wrong_java() {
    let doc = fixture("1.16.5", 8, "jre-legacy", "1.16");
    for (pointer, value) in [
        (
            "/libraries/1/downloads/classifiers/natives-linux/sha1",
            json!("bad"),
        ),
        (
            "/libraries/1/downloads/classifiers/natives-linux/size",
            json!(0),
        ),
        (
            "/libraries/1/downloads/classifiers/natives-linux/path",
            json!("../escape.jar"),
        ),
        (
            "/libraries/1/downloads/classifiers/natives-macos/url",
            json!("https://example.org/other.jar"),
        ),
        ("/libraries/1/downloads/artifact/size", json!(4)),
        ("/libraries/1/natives/linux", json!("natives-windows")),
        ("/libraries/1/extract/exclude", json!(["../"])),
        ("/javaVersion/component", json!("java-runtime-beta")),
        ("/javaVersion/majorVersion", json!(17)),
        ("/assetIndex/id", json!("../1.16")),
    ] {
        let mut corrupt = doc.clone();
        *corrupt.pointer_mut(pointer).unwrap() = value;
        let bytes = serde_json::to_vec(&corrupt).unwrap();
        assert!(
            parse_for("1.16.5", &bytes, Platform::new("linux", "x86_64").unwrap()).is_err(),
            "{pointer}"
        );
    }
}
