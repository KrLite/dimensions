use super::*;
use std::fs;

const URL: &str = "https://mediafilez.forgecdn.net/files/12/34/A.jar";

fn body(data: Value) -> Body {
    Body::builder().data(json!({"data": data}).to_string().as_bytes())
}

fn project(class: u32) -> Value {
    json!({"id": 7, "gameId": 432, "classId": class, "status": 4, "isAvailable": true,
        "allowModDistribution": true, "name": "Snow", "summary": "Winter",
        "authors": [{"name":"Ice"}], "downloadCount": 5_000_000_000u64})
}

fn file() -> Value {
    json!({"id": 20, "modId": 7, "gameId": 432, "fileStatus": 4, "isAvailable": true,
        "fileName":"A.jar", "displayName":"Release", "fileLength":3, "downloadUrl": URL,
        "hashes":[{"algo":1, "value":format!("{:X}",Sha1::digest(b"abc"))}],
        "gameVersions":["1.21.1", "Fabric"]})
}

fn catalog(project: Value, file: Value) -> impl Fn(&str, Option<&Value>) -> Result<Body, String> {
    move |path, data| {
        assert!(data.is_none());
        Ok(body(match path {
            "mods/7" => project.clone(),
            "mods/7/files/20" => file.clone(),
            "mods/7/files?index=0&pageSize=50" => json!([file]),
            _ => panic!("unexpected request: {path}"),
        }))
    }
}

#[test]
fn missing_or_invalid_authorization_does_not_expose_input() {
    for value in [None, Some(""), Some("  "), Some("never-print-this\r\n")] {
        let error = credential(value.map(str::to_owned)).unwrap_err();
        assert!(error.contains(KEY));
        assert!(!error.contains("never-print-this"));
    }
    let header = credential(Some("synthetic-test-value".into())).unwrap();
    assert!(header.is_sensitive());
    assert!(!format!("{header:?}").contains("synthetic-test-value"));
}

#[test]
fn platform_filters_and_external_links_are_scoped() {
    let api = |path: &str, _: Option<&Value>| {
        Ok(body(match path {
            "mods/7" => {
                json!({"gameId":432,"classId":4471,"id":7,"links":{"wikiUrl":"https://example.org/wiki","sourceUrl":"http://example.org","issuesUrl":"https://user@evil.test/","discordUrl":"https://127.0.0.1/a"}})
            }
            "mods/7/description" => json!("<p>Pack</p>"),
            "minecraft/version?sortDescending=true" => {
                json!([{"versionString":"1.21","approved":true}])
            }
            "minecraft/modloader" => json!([{"type":4},{"type":4}]),
            "categories?gameId=432&classId=4471" => {
                json!([{"id":12,"name":"Magic","classId":4471,"gameId":432}])
            }
            _ => panic!(),
        }))
    };
    let details = details_with(&api, 7).unwrap();
    assert_eq!(details.body, "<p>Pack</p>");
    assert_eq!(
        details.links,
        [("Wiki".into(), "https://example.org/wiki".into())]
    );
    let options = filters_with(&api).unwrap();
    assert_eq!(options.loaders.len(), 1);
    assert_eq!(options.loaders[0].id, "4");
    assert_eq!(options.versions[0].id, "1.21");
    assert_eq!(options.categories[0].id, "12");
    assert!(options.major_versions.is_empty());
}

#[test]
fn filtered_modpacks_use_platform_ids_and_only_official_links() {
    let rows = filtered(
        &|path, _| {
            let args: HashMap<_, _> =
                url::form_urlencoded::parse(path.split_once('?').unwrap().1.as_bytes()).collect();
            assert_eq!(args["sortField"], "6");
            assert_eq!(args["sortOrder"], "desc");
            assert_eq!(args["categoryIds"], "[12,34]");
            assert_eq!(args["gameVersions"], r#"["1.20.1"]"#);
            assert_eq!(args["modLoaderTypes"], "[1,4]");
            let mut p = project(MODPACK);
            p["links"] = json!({"websiteUrl":"https://www.curseforge.com/minecraft/modpacks/test"});
            p["authors"][0]["url"] = json!("https://www.curseforge.com@evil.test/a");
            Ok(body(json!([p])))
        },
        MODPACK,
        "",
        30,
        Some("downloads"),
        pack::Filters {
            tags: &["12".into(), "34".into()],
            loaders: &["1".into(), "4".into()],
            versions: &["1.20.1".into()],
            open_source: false,
        },
    )
    .unwrap();
    assert!(rows[0].project_url.is_some());
    assert!(rows[0].author_url.is_none());
}

#[test]
fn page_cursor_uses_platform_counts_before_filtering_and_stops_at_limit() {
    let api = |path: &str, _: Option<&Value>| {
        let args: HashMap<_, _> =
            url::form_urlencoded::parse(path.split_once('?').unwrap().1.as_bytes()).collect();
        let index = args["index"].parse::<usize>().unwrap();
        let count = if index == 9_990 { 10 } else { 30 };
        let rows = (0..count)
            .map(|_| {
                let mut wrong = project(MODPACK);
                wrong["gameId"] = json!(1);
                wrong
            })
            .collect::<Vec<_>>();
        Ok(Body::builder().data(
            json!({"data":rows,"pagination":{"index":index,"resultCount":count,"totalCount":10_500}})
                .to_string(),
        ))
    };
    let first = search_page_with(&api, MODPACK, "", 0).unwrap();
    assert!(first.projects.is_empty());
    assert_eq!(first.next_offset, Some(30));
    let last = search_page_with(&api, MODPACK, "", 9_990).unwrap();
    assert!(last.projects.is_empty());
    assert_eq!(last.next_offset, None);
    let past = search_page_with(
        &|_, _| panic!("10,000 cursor requested network"),
        MODPACK,
        "",
        10_000,
    )
    .unwrap();
    assert!(past.projects.is_empty());
    assert_eq!(past.next_offset, None);
}

#[test]
fn offline_curseforge_fails_closed_without_requests() {
    let calls = std::sync::atomic::AtomicUsize::new(0);
    crate::download::cache_only(true, || {
        assert!(
            search_page_with(
                &|_, _| {
                    calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    Ok(body(json!([])))
                },
                MODPACK,
                "",
                0,
            )
            .is_err()
        );
    });
    assert_eq!(calls.load(std::sync::atomic::Ordering::Relaxed), 0);
}

#[test]
fn cancelled_resolution_and_stream_make_no_further_requests() {
    use std::sync::atomic::{AtomicUsize, Ordering};

    let cancel = AtomicBool::new(true);
    let calls = AtomicUsize::new(0);
    let pins = [Reference {
        project: 7,
        file: 20,
        required: true,
    }];
    assert!(
        resolve_with(
            &|_, _| {
                calls.fetch_add(1, Ordering::Relaxed);
                Ok(body(json!([])))
            },
            &pins,
            &cancel,
        )
        .is_err()
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);

    let artifact = Artifact {
        path: "A.jar".into(),
        size: 3,
        sha1: format!("{:x}", Sha1::digest(b"abc")),
        url: URL.into(),
    };
    assert_eq!(
        artifact
            .verify(&b"abc"[..], io::sink(), &cancel)
            .unwrap_err()
            .kind(),
        io::ErrorKind::Interrupted
    );
    cancel.store(false, Ordering::Relaxed);
    artifact.verify(&b"abc"[..], io::sink(), &cancel).unwrap();
}

#[test]
fn operation_cancellation_during_curseforge_stream_never_publishes() {
    use std::io::Cursor;

    struct CancelReader {
        root: PathBuf,
        id: String,
        bytes: Cursor<&'static [u8]>,
    }
    impl Read for CancelReader {
        fn read(&mut self, output: &mut [u8]) -> io::Result<usize> {
            let count = self.bytes.read(output)?;
            if count != 0 {
                crate::operation::cancel(&self.root, &self.id);
            }
            Ok(count)
        }
    }

    let root = tempfile::tempdir().unwrap();
    let cache = root.path().join("cache");
    let operation = crate::operation::Operation::begin(root.path(), "archive");
    let id = operation.id().to_owned();
    let requests = std::cell::Cell::new(0);
    let result = operation.run(|| {
        fetch_with(
            &catalog(project(MOD), file()),
            &|url| {
                assert_eq!(url, URL);
                requests.set(requests.get() + 1);
                Ok(Body::builder().reader(CancelReader {
                    root: root.path().to_owned(),
                    id: id.clone(),
                    bytes: Cursor::new(b"abc"),
                }))
            },
            &cache,
            MOD,
            7,
            20,
        )
    });
    assert!(result.unwrap_err().contains(crate::operation::CANCELLED));
    assert_eq!(requests.get(), 1);
    let folder = cache.join("curseforge");
    assert!(
        !folder.exists()
            || fs::read_dir(folder)
                .unwrap()
                .all(|entry| fs::read_dir(entry.unwrap().path())
                    .unwrap()
                    .next()
                    .is_none())
    );
}

#[test]
fn search_prefers_trusted_thumbnails_and_falls_back_to_the_logo() {
    let thumb = "https://media.forgecdn.net/avatars/thumbnails/1/2/icon.png";
    let full = "https://mediafilez.forgecdn.net/avatars/1/2/icon.png";
    let bad = "https://media.forgecdn.net@evil.test/icon.png";
    for (thumbnail, url, expected) in [
        (thumb, full, Some(thumb)),
        (bad, full, Some(full)),
        (bad, bad, None),
    ] {
        let mut p = project(MODPACK);
        p["logo"] = json!({"thumbnailUrl":thumbnail,"url":url});
        let rows = search_with(&|_, _| Ok(body(json!([p]))), MODPACK, "", 0).unwrap();
        assert_eq!(rows[0].icon_url.as_deref(), expected);
    }
}

#[test]
fn search_scopes_minecraft_and_releases_retain_loader_and_game() {
    let query = "a&gameId=1 +雪";
    let rows = search_with(
        &|path, _| {
            let (endpoint, args) = path.split_once('?').unwrap();
            assert_eq!(endpoint, "mods/search");
            let params: HashMap<_, _> = url::form_urlencoded::parse(args.as_bytes()).collect();
            assert_eq!(params["searchFilter"], query);
            assert_eq!(params["gameId"], "432");
            assert_eq!(params["classId"], "6");
            assert_eq!(params["index"], "30");
            let mut wrong = project(MOD);
            wrong["gameId"] = json!(1);
            Ok(body(json!([
                wrong,
                project(MODPACK),
                project(MOD),
                project(MOD)
            ])))
        },
        MOD,
        query,
        30,
    )
    .unwrap();
    assert_eq!(
        rows,
        [PackProject {
            project_url: None,
            author_url: None,
            icon_url: None,
            id: "7".into(),
            title: "Snow".into(),
            description: "Winter".into(),
            author: "Ice".into(),
            downloads: 5_000_000_000
        }]
    );
    let versions = releases_with(&catalog(project(MOD), file()), MOD, 7).unwrap();
    assert_eq!(
        versions,
        [PackRelease {
            release_type: String::new(),
            id: "20".into(),
            name: "Release".into(),
            number: "A.jar".into(),
            games: vec!["1.21.1".into()],
            loaders: vec!["Fabric".into()]
        }]
    );
}

#[test]
fn unlisted_approved_project_still_requires_an_authorized_file() {
    let mut p = project(MOD);
    p["isAvailable"] = json!(false);
    assert_eq!(
        releases_with(&catalog(p.clone(), file()), MOD, 7).unwrap()[0].id,
        "20"
    );
    let mut blocked = file();
    blocked["downloadUrl"] = Value::Null;
    assert!(releases_with(&catalog(p.clone(), blocked), MOD, 7).is_err());
    p["status"] = json!(9);
    assert!(releases_with(&catalog(p, file()), MOD, 7).is_err());
}

#[test]
fn approved_release_pages_keep_order_and_do_not_fetch_past_the_last_record() {
    let rows = releases_with(&|path,_| {
        if path=="mods/7" {return Ok(body(project(MOD)));}
        let start=match path {"mods/7/files?index=0&pageSize=50"=>0,"mods/7/files?index=50&pageSize=50"=>50,"mods/7/files?index=100&pageSize=50"=>100,_=>panic!("unexpected {path}")};
        let data: Vec<_>=(start..(start+50).min(101)).map(|n|{let mut row=file();row["id"]=json!(n+1);row}).collect();
        Ok(Body::builder().data(json!({"data":data,"pagination":{"index":start,"resultCount":data.len(),"totalCount":101}}).to_string()))
    }, MOD,7).unwrap();
    assert!(
        rows.iter()
            .map(|r| r.id.parse::<usize>().unwrap())
            .eq(1..=101)
    );
}

#[test]
fn denied_projects_and_files_block_even_a_cached_download() {
    let cache = tempfile::tempdir().unwrap();
    let path = fetch_with(
        &catalog(project(MOD), file()),
        &|url| {
            assert_eq!(url, URL);
            Ok(Body::builder().data(b"abc"))
        },
        cache.path(),
        MOD,
        7,
        20,
    )
    .unwrap();
    let mut denied = project(MOD);
    denied["allowModDistribution"] = json!(false);
    let mut cases = vec![(denied, file())];
    for (field, value) in [
        ("downloadUrl", Value::Null),
        ("downloadUrl", json!("")),
        ("isAvailable", json!(false)),
        ("fileStatus", json!(7)),
        ("isEarlyAccessContent", json!(true)),
    ] {
        let mut row = file();
        row[field] = value;
        cases.push((project(MOD), row));
    }
    for (p, row) in cases {
        let api = catalog(p, row);
        assert!(
            releases_with(&api, MOD, 7)
                .unwrap_err()
                .contains(RESTRICTED)
        );
        let error = fetch_with(
            &api,
            &|_| panic!("unauthorized download"),
            cache.path(),
            MOD,
            7,
            20,
        )
        .unwrap_err();
        assert!(error.contains(RESTRICTED));
    }
    assert_eq!(fs::read(path).unwrap(), b"abc");
}

#[test]
fn rejects_wrong_project_file_type_hash_or_origin_before_download() {
    let cache = tempfile::tempdir().unwrap();
    let check = |p, row| {
        assert!(
            fetch_with(
                &catalog(p, row),
                &|_| panic!("untrusted download"),
                cache.path(),
                MOD,
                7,
                20
            )
            .is_err()
        );
    };
    check(project(RESOURCE_PACK), file());
    for (field, value) in [
        ("modId", json!(5)),
        ("id", json!(9)),
        ("gameId", json!(1)),
        ("fileName", json!("../A.jar")),
        ("fileName", json!("A.zip")),
        ("isServerPack", json!(true)),
        ("fileLength", json!(0)),
        ("hashes", json!([])),
        ("hashes", json!([{"algo":2,"value":"0".repeat(32)}])),
        (
            "downloadUrl",
            json!("https://mediafilez.forgecdn.net@evil.test/A.jar"),
        ),
        (
            "downloadUrl",
            json!("https://mediafilez.forgecdn.net.evil.test/A.jar"),
        ),
        ("downloadUrl", json!("http://mediafilez.forgecdn.net/A.jar")),
    ] {
        let mut row = file();
        row[field] = value;
        check(project(MOD), row);
    }
    assert!(fs::read_dir(cache.path()).unwrap().next().is_none());
}

#[test]
fn malformed_body_and_cache_collision_never_replace_a_file() {
    let cache = tempfile::tempdir().unwrap();
    let api = catalog(project(MOD), file());
    let fetch = |get: &Request<'_>| fetch_with(&api, get, cache.path(), MOD, 7, 20);
    let path = cache
        .path()
        .join("curseforge")
        .join(format!("{:x}", Sha1::digest(b"abc")))
        .join("A.jar");
    for data in ["ab", "abd", "abcd"] {
        assert!(fetch(&|_| Ok(Body::builder().data(data.as_bytes()))).is_err());
        assert!(!path.exists());
    }
    assert!(
        fetch(&|_| {
            fs::write(&path, b"existing").unwrap();
            Ok(Body::builder().data(b"abc"))
        })
        .is_err()
    );
    assert!(fetch(&|_| panic!("should not overwrite")).is_err());
    assert_eq!(fs::read(path).unwrap(), b"existing");
}

#[test]
fn a_valid_checksum_does_not_turn_a_non_pack_into_a_modpack() {
    let cache = tempfile::tempdir().unwrap();
    let mut row = file();
    row["fileName"] = json!("other.zip");
    row["downloadUrl"] = json!("https://mediafilez.forgecdn.net/files/other.zip");
    let error = fetch_with(
        &catalog(project(MODPACK), row),
        &|_| Ok(Body::builder().data(b"abc")),
        cache.path(),
        MODPACK,
        7,
        20,
    )
    .unwrap_err();
    assert!(error.contains("ZIP"));
}

pub(crate) fn resolve_mod(files: &[Reference]) -> Vec<Artifact> {
    resolve_with(
        &|path, data| {
            Ok(match path {
                "mods" => {
                    assert_eq!(data, Some(&json!({"modIds":[7]})));
                    body(json!([project(MOD)]))
                }
                "mods/files" => {
                    assert_eq!(data, Some(&json!({"fileIds":[20]})));
                    body(json!([file()]))
                }
                _ => panic!("unexpected request"),
            })
        },
        files,
        &AtomicBool::new(false),
    )
    .unwrap()
}

#[test]
fn missing_or_mismatched_batch_response_cannot_substitute_a_file() {
    let pins = [Reference {
        project: 7,
        file: 20,
        required: true,
    }];
    let mut wrong = file();
    wrong["modId"] = json!(8);
    let mut restricted = file();
    restricted["downloadUrl"] = Value::Null;
    for data in [
        json!([]),
        json!([wrong]),
        json!([restricted]),
        json!([file(), file()]),
    ] {
        let api = |path: &str, _: Option<&Value>| {
            Ok(body(if path == "mods" {
                json!([project(MOD)])
            } else {
                data.clone()
            }))
        };
        assert!(resolve_with(&api, &pins, &AtomicBool::new(false)).is_err());
    }
}
