use super::*;
use serde_json::Value;
use sha2::{Digest, Sha512};
use std::{
    cell::Cell,
    collections::HashMap,
    fs,
    io::{Cursor, Write},
};
use ureq::Body;
use url::Url;
use zip::{ZipWriter, write::SimpleFileOptions};

const PROJECT: &str = "https://api.modrinth.com/v2/project/P1";
const VERSION: &str = "https://api.modrinth.com/v2/version/V1";
const CDN: &str = "https://cdn.modrinth.com/data/P1/versions/V1/Snow%20Day.zip";
const GAME: &str = "1.21.1";

fn body(row: &Value) -> Body {
    Body::builder().data(row.to_string().as_bytes())
}

fn project(kind: &str, loader: &str) -> Value {
    json!({"id": "P1", "project_type": kind, "loaders": [loader], "game_versions": [GAME]})
}

fn version(loader: &str, bytes: &[u8]) -> Value {
    json!({
        "id": "V1", "project_id": "P1", "status": "listed",
        "name": "Snow Day", "version_number": "1.0", "game_versions": ["1.21", GAME],
        "loaders": [loader], "files": [{
            "filename": "Snow Day.zip", "primary": true, "url": CDN, "size": bytes.len(),
            "file_type": null,
            "hashes": {"sha512": format!("{:X}", Sha512::digest(bytes))}
        }]
    })
}

fn zip(names: &[&str]) -> Vec<u8> {
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    for &name in names {
        writer
            .start_file(name, SimpleFileOptions::default())
            .unwrap();
        if name == "pack.mcmeta" {
            writer
                .write_all(br#"{"pack":{"description":"Sample","pack_format":15}}"#)
                .unwrap();
        }
    }
    writer.finish().unwrap().into_inner()
}

#[test]
fn rejects_unknown_kinds_and_missing_game() {
    for (kind, game) in [("Shader", GAME), ("modpack", GAME), ("datapack", "")] {
        assert!(search_content(kind, "", game, 0).is_err());
        assert!(content_releases(kind, "P1", game).is_err());
        assert!(fetch_content(Path::new("unused"), kind, "P1", "V1", game).is_err());
    }
}

#[test]
fn search_filters_by_game_and_type_including_multi_loader_datapacks() {
    for (kind, reported) in [
        ("resourcepack", "resourcepack"),
        ("shader", "shader"),
        ("datapack", "mod"),
    ] {
        let request = |url: &str| {
            let url = Url::parse(url).unwrap();
            let params: HashMap<_, _> = url.query_pairs().collect();
            assert_eq!(params["query"], "A+B &offset=0");
            assert_eq!(params["offset"], "30");
            assert_eq!(
                serde_json::from_str::<Value>(&params["facets"]).unwrap(),
                json!([[format!("project_type:{kind}")], ["versions:1.21.1"]])
            );
            let hit = |id: &str, ty: &str, tag: &str, game: &str| {
                json!({
                    "project_id": id, "project_type": ty, "categories": [tag], "versions": [game],
                    "title": "Snow", "author": "Ice", "downloads": 42, "description": "Winter"
                })
            };
            Ok(body(&json!({"hits": [
                hit("P2", reported, kind, "1.21"), hit("P3", "mod", "fabric", GAME),
                hit("P1", reported, kind, GAME), hit("P1", reported, kind, GAME)
            ]})))
        };
        let content = Some(Content::new(kind, GAME).unwrap());
        let rows = search_with(&request, content, "A+B &offset=0", 30).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "P1");
    }
}

#[test]
fn releases_and_pinned_downloads_enforce_the_same_version_constraints() {
    let content = Some(Content::new("datapack", GAME).unwrap());
    let valid = version("datapack", b"test");
    let mut invalid = Vec::new();
    for (field, value) in [
        ("/project_id", json!("P2")),
        ("/loaders", json!(["fabric"])),
        ("/game_versions", json!(["1.21"])),
        ("/files/0/file_type", json!("required-resource-pack")),
        ("/files/0/url", json!(CDN.replace("/P1/", "/P2/"))),
        ("/files/0/url", json!(CDN.replace("/V1/", "/V2/"))),
        (
            "/files/0/url",
            json!(CDN.replace("cdn.modrinth.com", "example.org")),
        ),
        ("/files/0/filename", json!("../Snow Day.zip")),
    ] {
        let mut row = valid.clone();
        *row.pointer_mut(field).unwrap() = value;
        invalid.push(row);
    }
    let mut jar = valid.clone();
    jar["files"][0]["filename"] = json!("Snow Day.jar");
    jar["files"][0]["url"] = json!(CDN.replace(".zip", ".jar"));
    let mut extra = valid["files"][0].clone();
    extra["primary"] = json!(false);
    jar["files"].as_array_mut().unwrap().push(extra);
    invalid.push(jar);
    let project = project("mod", "datapack");
    let dir = tempfile::tempdir().unwrap();
    for row in &invalid {
        let request = |url: &str| match url {
            PROJECT => Ok(body(&project)),
            VERSION => Ok(body(row)),
            _ => panic!("unexpected download: {url}"),
        };
        assert!(fetch_with(&request, content, dir.path(), "P1", "V1").is_err());
    }
    invalid.push(valid);
    let request = |url: &str| {
        if url == PROJECT {
            return Ok(body(&project));
        }
        let url = Url::parse(url).unwrap();
        assert_eq!(url.path(), "/v2/project/P1/version");
        let params: HashMap<_, _> = url.query_pairs().collect();
        assert_eq!(params["game_versions"], r#"["1.21.1"]"#);
        assert_eq!(params["loaders"], r#"["datapack"]"#);
        Ok(body(&json!(invalid)))
    };
    let rows = releases_with(&request, content, "P1").unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].games, ["1.21", GAME]);
    assert_eq!(rows[0].loaders, ["datapack"]);
}

#[test]
fn project_must_match_before_listing_or_fetching() {
    let content = Some(Content::new("datapack", GAME).unwrap());
    let mut other = project("datapack", "datapack");
    other["id"] = json!("P2");
    for row in [other, project("mod", "fabric"), project("shader", "iris")] {
        let request = |url: &str| {
            assert_eq!(url, PROJECT);
            Ok(body(&row))
        };
        assert!(releases_with(&request, content, "P1").is_err());
        assert!(fetch_with(&request, content, Path::new("unused"), "P1", "V1").is_err());
    }
}

#[test]
fn verifies_zip_and_reuses_only_intact_cached_bytes_without_overwriting() {
    for (kind, loader, marker) in [
        ("resourcepack", "minecraft", "assets/a/lang/en_us.json"),
        ("shader", "iris", "shaders/world0/sky.fsh"),
        ("datapack", "datapack", "data/a/function/start.mcfunction"),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let bytes = zip(&["pack.mcmeta", marker]);
        let downloads = Cell::new(0);
        let fetch = |data: &[u8]| {
            let request = |url: &str| match url {
                PROJECT => Ok(body(&project(kind, loader))),
                VERSION => Ok(body(&version(loader, &bytes))),
                CDN => {
                    downloads.set(downloads.get() + 1);
                    Ok(Body::builder().data(data))
                }
                _ => panic!("unexpected URL: {url}"),
            };
            let content = Some(Content::new(kind, GAME).unwrap());
            fetch_with(&request, content, dir.path(), "P1", "V1")
        };
        let other = vec![0; bytes.len()];
        assert!(fetch(&other).is_err());
        assert!(fetch(&bytes[..bytes.len() - 1]).is_err());
        let path = fetch(&bytes).unwrap();
        assert_eq!(path.file_name().unwrap(), "Snow Day.zip");
        assert_eq!(fetch(&[]).unwrap(), path);
        assert_eq!(downloads.get(), 3);
        fs::write(&path, &other).unwrap();
        assert!(fetch(&bytes).is_err());
        assert_eq!(fs::read(path).unwrap(), other);
    }
}

#[test]
fn refuses_non_zip_wrong_payload_and_concurrent_cache_collision() {
    let dir = tempfile::tempdir().unwrap();
    let content = Some(Content::new("datapack", GAME).unwrap());
    let fetch = |bytes: &[u8], collision: bool| {
        let path = dir
            .path()
            .join("modrinth")
            .join(format!("{:x}", Sha512::digest(bytes)))
            .join("Snow Day.zip");
        let request = |url: &str| match url {
            PROJECT => Ok(body(&project("mod", "datapack"))),
            VERSION => Ok(body(&version("datapack", bytes))),
            CDN => {
                if collision {
                    fs::write(&path, b"unrelated").unwrap();
                }
                Ok(Body::builder().data(bytes))
            }
            _ => panic!("unexpected URL: {url}"),
        };
        assert!(fetch_with(&request, content, dir.path(), "P1", "V1").is_err());
        if collision {
            assert_eq!(fs::read(path).unwrap(), b"unrelated");
        } else {
            assert!(!path.exists());
        }
    };
    fetch(b"not a zip", false);
    fetch(&zip(&["pack.mcmeta", "assets/a/icon.png"]), false);
    fetch(
        &zip(&["pack.mcmeta", "data/a/function/start.mcfunction"]),
        true,
    );
}
