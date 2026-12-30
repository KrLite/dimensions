use super::{
    META, cache, catalog, java_major, resolve, supported_id,
    versions::{CATALOG, MANIFEST, VERSION_LIMIT, fetch_version, target},
};
use crate::download;
use serde_json::{Value, json};
use sha1::{Digest, Sha1};
use std::fs;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use ureq::{Body, Error, http::Response};

const HASH: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";

fn entry(id: &str, kind: &str, sha1: &str) -> Value {
    let name = id.replace(' ', "%20");
    json!({"id": id, "type": kind, "sha1": sha1, "url": format!("{META}/{sha1}/{name}.json")})
}

pub(crate) fn test_catalog(root: &Path, id: &str, bytes: &[u8]) {
    let hash = format!("{:x}", Sha1::digest(bytes));
    let row = entry(id, target(id).unwrap().1, &hash);
    cache::write(
        root,
        Path::new(CATALOG),
        &serde_json::to_vec(&json!({"versions": [row]})).unwrap(),
    )
    .unwrap();
}

#[test]
fn eligibility_follows_java_transitions_and_mojang_version_syntax() {
    for id in ["1.13", "1.13.1", "1.14.4", "1.15", "1.16.5"] {
        assert_eq!(java_major(id), Some(8), "{id}");
    }
    for id in ["1.18", "1.18.2", "1.19.4", "1.20", "1.20.1", "1.20.4"] {
        assert_eq!(java_major(id), Some(17), "{id}");
    }
    for id in [
        "24w14a",
        "24w21b",
        "1.20.5-pre1",
        "1.20.5",
        "1.20.6-rc1",
        "1.21",
        "25w02a",
        "25w14craftmine",
        "1.21.11",
    ] {
        assert_eq!(java_major(id), Some(21), "{id}");
    }
    for id in [
        "26.1-snapshot-1",
        "26.1-pre-2",
        "26.1.1-rc-1",
        "26w14a",
        "26.2",
        "27.1",
    ] {
        assert_eq!(java_major(id), Some(25), "{id}");
    }
    for id in [
        "",
        "1.12.2",
        "1.13.3",
        "1.14.5",
        "1.15.3",
        "1.16.6",
        "1.17.1",
        "1.18.3",
        "1.19.5",
        "1.20.4-rc1",
        "23w51b",
        "24w13a",
        "24w14potato",
        "24w54a",
        "25w00a",
        "26w1a",
        "26.01",
        "26.1-pre1",
        "1.21-rc-1",
        "26.1-snapshot-0",
        "26.1+local",
        "../26.3",
        "26.3/xx",
        "1.21\\x",
        "26.3.",
        "26.3..1",
        "26.1-rc-1\0",
    ] {
        assert!(!supported_id(id), "{id}");
    }
}

#[test]
fn offline_catalog_keeps_order_kinds_and_incompatible_history() {
    let cache = tempfile::tempdir().unwrap();
    let bytes = serde_json::to_vec(&json!({"versions": [
        entry("26.1-snapshot-1", "snapshot", HASH),
        entry("1.20.5", "release", HASH),
        entry("24w14potato", "snapshot", HASH),
        entry("1.20.4", "release", HASH),
        entry("1.18.2", "release", HASH),
        entry("1.17.1", "release", HASH),
        entry("1.16.5", "release", HASH),
        entry("3D Shareware v1.34", "snapshot", HASH),
        entry("b1.8", "old_beta", HASH),
        entry("rd-132211", "old_alpha", HASH),
    ]}))
    .unwrap();
    cache::write(cache.path(), Path::new(CATALOG), &bytes).unwrap();
    let rows = download::cache_only(true, || catalog(cache.path(), true)).unwrap();
    assert_eq!(
        rows.iter()
            .map(|r| (r.id.as_str(), r.kind.as_str(), r.supported))
            .collect::<Vec<_>>(),
        [
            ("26.1-snapshot-1", "snapshot", true),
            ("1.20.5", "release", true),
            ("24w14potato", "snapshot", false),
            ("1.20.4", "release", true),
            ("1.18.2", "release", cfg!(target_arch = "x86_64")),
            ("1.17.1", "release", false),
            ("1.16.5", "release", cfg!(target_arch = "x86_64")),
            ("3D Shareware v1.34", "snapshot", false),
            ("b1.8", "old_beta", false),
            ("rd-132211", "old_alpha", false),
        ]
    );
}

#[test]
fn trusted_builtins_survive_corrupt_and_oversized_managed_metadata_offline() {
    let cache = tempfile::tempdir().unwrap();
    let catalog_path = Path::new(CATALOG);
    let version_path = Path::new("versions/26.3/26.3.json");
    download::cache_only(true, || {
        for bytes in [b"bad catalog".to_vec(), vec![b'x'; 4 * 1024 * 1024 + 1]] {
            cache::write(cache.path(), catalog_path, &bytes).unwrap();
            let rows = catalog(cache.path(), false).unwrap();
            assert_eq!(
                rows.iter().map(|row| row.id.as_str()).collect::<Vec<_>>(),
                ["26.4.1", "26.3", "1.21.11"]
            );
            assert_eq!(fs::read(cache.path().join(catalog_path)).unwrap(), bytes);
        }
        for bytes in [
            b"bad version".to_vec(),
            vec![b'x'; VERSION_LIMIT as usize + 1],
        ] {
            cache::write(cache.path(), version_path, &bytes).unwrap();
            let release = resolve(cache.path(), "26.3").unwrap();
            assert_eq!(
                (release.index.as_str(), release.artifact.size),
                ("34", 45_476)
            );
            assert_eq!(fs::read(cache.path().join(version_path)).unwrap(), bytes);
        }
    });
}

#[test]
fn rejects_duplicate_or_untrusted_catalog_pins() {
    let row = entry("1.20.5", "release", HASH);
    let cache = tempfile::tempdir().unwrap();
    let read = |versions: Value| {
        let bytes = serde_json::to_vec(&json!({"versions": versions})).unwrap();
        cache::write(cache.path(), Path::new(CATALOG), &bytes).unwrap();
        catalog(cache.path(), false).is_err()
    };
    assert!(read(json!([row, row])));
    assert!(read(json!([entry("../1.20.5", "release", HASH)])));
    assert!(read(json!([entry("1.20.5", "release", "bad")])));
    assert!(read(json!([entry("1.20.5", "old_alpha", HASH)])));
    for url in [
        format!("http://piston-meta.mojang.com/v1/packages/{HASH}/1.20.5.json"),
        format!("{META}/{HASH}/1.21.json"),
        format!("{META}/{HASH}/1.20.5.json?other"),
        format!("{META}/{}/1.20.5.json", "0".repeat(40)),
    ] {
        let mut corrupt = row.clone();
        corrupt["url"] = json!(url);
        assert!(read(json!([corrupt])));
    }
}

#[test]
fn offline_without_a_catalog_retains_all_three_original_pins() {
    let cache = tempfile::tempdir().unwrap();
    download::cache_only(true, || {
        let rows = catalog(cache.path(), true).unwrap();
        let ids = rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>();
        assert_eq!(ids, ["26.4.1", "26.3", "1.21.11"]);
        for (id, major, index, size) in [
            ("26.4.1", 25, "36", 47_944),
            ("26.3", 25, "34", 45_476),
            ("1.21.11", 21, "29", 42_248),
            ("1.20.1", 17, "5", 35_038),
        ] {
            let release = resolve(cache.path(), id).unwrap();
            assert_eq!(
                (release.major, release.index.as_str(), release.artifact.size),
                (major, index, size)
            );
            assert_eq!(
                release.artifact.url,
                format!("{META}/{}/{id}.json", release.artifact.sha1)
            );
        }
        if cfg!(target_arch = "x86_64") {
            let release = resolve(cache.path(), "1.16.5").unwrap();
            assert_eq!((release.major, release.index.as_str()), (8, "1.16"));
        } else {
            assert!(resolve(cache.path(), "1.16.5").is_err());
        }
        assert!(
            resolve(cache.path(), "1.20.5")
                .unwrap_err()
                .contains("offline")
        );
    });
}

#[test]
fn scoped_cancellation_stops_metadata_before_request_and_source_fallback() {
    let url = format!("{META}/{HASH}/24w14a.json");
    for cancel_before in [true, false] {
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(cancel_before));
        let calls = AtomicUsize::new(0);
        let result = crate::operation::with_cancellation(cancel.clone(), || {
            fetch_version("24w14a", &url, HASH, true, &|_| {
                calls.fetch_add(1, Ordering::Relaxed);
                cancel.store(true, Ordering::Relaxed);
                Err(Error::ConnectionFailed)
            })
        });
        assert!(result.unwrap_err().contains("cancelled"));
        assert_eq!(calls.into_inner(), usize::from(!cancel_before));
    }
}

#[test]
fn cancellation_between_mirror_hops_stops_after_one_request() {
    let url = format!("{META}/{HASH}/24w14a.json");
    let cancelled = std::sync::atomic::AtomicBool::new(false);
    let calls = AtomicUsize::new(0);
    let result = download::mirror_package_with(
        &url,
        &|source| {
            assert_eq!(calls.fetch_add(1, Ordering::Relaxed), 0);
            assert!(source.starts_with("https://bmclapi2.bangbang93.com/"));
            cancelled.store(true, Ordering::Relaxed);
            Ok(Response::builder()
                .status(302)
                .header("location", "https://cdn.mcsw.io/next")
                .body(Body::builder().data("abc"))?)
        },
        &|| {
            if cancelled.load(Ordering::Relaxed) {
                Err("Download cancelled".into())
            } else {
                Ok(())
            }
        },
    );
    assert!(result.unwrap_err().contains("cancelled"));
    assert_eq!(calls.into_inner(), 1);
}

#[test]
fn only_pinned_versions_use_the_mirror_and_both_sources_must_match() {
    let id = "24w14a";
    let url = format!("{META}/{HASH}/{id}.json");
    let mirror = format!("https://bmclapi2.bangbang93.com/v1/packages/{HASH}/{id}.json");
    assert!(
        download::mirror_package(MANIFEST, &|_| unreachable!())
            .unwrap()
            .is_none()
    );
    for case in [
        "disabled",
        "hit",
        "404",
        "corrupt",
        "oversize",
        "both corrupt",
    ] {
        let calls = AtomicUsize::new(0);
        let result = fetch_version(id, &url, HASH, case != "disabled", &|source| {
            let first = calls.fetch_add(1, Ordering::Relaxed) == 0;
            let data = if first && case != "disabled" {
                assert_eq!(source, mirror);
                match case {
                    "hit" => "abc",
                    "404" => return Err(Error::StatusCode(404)),
                    "oversize" => {
                        let bytes = vec![0; VERSION_LIMIT as usize + 1];
                        return Ok(Response::new(Body::builder().data(bytes)));
                    }
                    _ => "bad",
                }
            } else {
                assert_eq!(source, url);
                if case == "both corrupt" { "bad" } else { "abc" }
            };
            Ok(Response::new(Body::builder().data(data)))
        });
        let expected = if matches!(case, "disabled" | "hit") {
            1
        } else {
            2
        };
        assert_eq!(calls.into_inner(), expected, "{case}");
        if case == "both corrupt" {
            assert!(result.unwrap_err().contains("SHA-1"));
        } else {
            assert_eq!(result.unwrap(), b"abc", "{case}");
        }
    }
}

#[test]
fn corrupt_external_launcher_metadata_is_not_repaired_as_managed_cache() {
    let runtime = tempfile::tempdir().unwrap();
    let launcher = tempfile::tempdir().unwrap();
    let id = "1.20.5";
    test_catalog(runtime.path(), id, b"abc");
    cache::write(
        launcher.path(),
        Path::new("versions/1.20.5/1.20.5.json"),
        b"bad",
    )
    .unwrap();
    let error = download::cache_only(true, || {
        super::versions::resolve_from(runtime.path(), id, launcher.path()).unwrap_err()
    });
    assert!(error.contains("launcher cache"), "{error}");
    assert!(!runtime.path().join("versions/1.20.5/1.20.5.json").exists());
}

#[test]
fn offline_snapshot_requires_both_the_exact_checksum_and_valid_content() {
    let cache = tempfile::tempdir().unwrap();
    let id = "24w14a";
    let path = Path::new("versions/24w14a/24w14a.json");
    let mut metadata = json!({
        "id": id, "type": "snapshot", "mainClass": "net.minecraft.client.main.Main",
        "javaVersion": {"majorVersion": 21, "component": "java-runtime-delta"},
        "assetIndex": {"id": "16", "sha1": HASH, "size": 123, "url": format!("{META}/{HASH}/16.json")},
        "downloads": {"client": {"sha1": HASH, "size": 3, "url": format!("https://piston-data.mojang.com/v1/objects/{HASH}/client.jar")}},
        "libraries": []
    });
    download::cache_only(true, || {
        let bytes = serde_json::to_vec(&metadata).unwrap();
        test_catalog(cache.path(), id, &bytes);
        assert!(resolve(cache.path(), id).is_err());
        cache::write(cache.path(), path, &bytes).unwrap();
        let release = resolve(cache.path(), id).unwrap();
        assert_eq!(
            (release.major, release.index.as_str(), release.kind.as_str()),
            (21, "16", "snapshot")
        );
        assert_eq!(release.artifact.path, path);
        assert_eq!(release.artifact.size, bytes.len() as u64);
        assert_eq!(release.artifact.sha1, format!("{:x}", Sha1::digest(&bytes)));
        metadata["downloads"]["client"]["size"] = json!(4);
        fs::write(
            cache.path().join(path),
            serde_json::to_vec(&metadata).unwrap(),
        )
        .unwrap();
        assert!(resolve(cache.path(), id).unwrap_err().contains("SHA-1"));
        metadata["downloads"]["client"]["url"] = json!("https://example.org/client.jar");
        let bytes = serde_json::to_vec(&metadata).unwrap();
        test_catalog(cache.path(), id, &bytes);
        fs::write(cache.path().join(path), bytes).unwrap();
        assert!(
            resolve(cache.path(), id)
                .unwrap_err()
                .contains("Unexpected")
        );
    });
}

#[cfg(unix)]
#[test]
fn rejects_linked_catalog_directories() {
    let cache = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    std::os::unix::fs::symlink(outside.path(), cache.path().join("versions")).unwrap();
    assert!(catalog(cache.path(), false).is_err());
    assert!(cache::write(cache.path(), Path::new(CATALOG), b"{}").is_err());
    assert!(!outside.path().join("version_manifest_v2.json").exists());
}
