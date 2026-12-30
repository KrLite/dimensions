use super::*;
use std::{cell::Cell, fs};
use ureq::{Body, http::Response};

fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 2, 2);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[0; 16]).unwrap();
    writer.finish().unwrap();
    bytes
}

fn response(status: u16, content_type: &str, body: Vec<u8>) -> Response<Body> {
    Response::builder()
        .status(status)
        .header("Content-Type", content_type)
        .header("Content-Length", body.len())
        .body(Body::builder().data(body))
        .unwrap()
}

#[test]
fn offline_hits_are_root_isolated_and_misses_make_zero_requests() {
    let tmp = tempfile::tempdir().unwrap();
    let release = tmp.path().join("release");
    let preview = tmp.path().join("preview");
    let url = "https://cdn.example/assets/icon.png";
    let image = png();
    let calls = Cell::new(0);
    let path = fetch_with(&release, url, Kind::Icon, false, &mut |_| {
        calls.set(calls.get() + 1);
        Ok(response(200, "image/png", image.clone()))
    })
    .unwrap();
    assert_eq!(calls.get(), 1);
    assert!(path.starts_with(release.join("runtime/media/icon")));

    calls.set(0);
    assert_eq!(
        fetch_with(&release, url, Kind::Icon, true, &mut |_| {
            calls.set(calls.get() + 1);
            unreachable!()
        })
        .unwrap(),
        path
    );
    assert_eq!(calls.get(), 0);
    assert!(
        fetch_with(&preview, url, Kind::Icon, true, &mut |_| {
            calls.set(calls.get() + 1);
            unreachable!()
        })
        .unwrap_err()
        .contains("offline")
    );
    assert_eq!(calls.get(), 0);
    assert!(!preview.exists());
}

#[test]
fn every_redirect_is_revalidated_before_another_request() {
    let tmp = tempfile::tempdir().unwrap();
    let calls = Cell::new(0);
    let result = fetch_with(
        tmp.path(),
        "https://cdn.example/start",
        Kind::Image,
        false,
        &mut |_| {
            calls.set(calls.get() + 1);
            Ok(Response::builder()
                .status(302)
                .header("Location", "https://127.0.0.1/private.png")
                .body(Body::builder().data([]))
                .unwrap())
        },
    );
    assert!(result.unwrap_err().contains("address"));
    assert_eq!(calls.get(), 1);
    assert!(!tmp.path().join("runtime/media/image").exists());
}

#[test]
fn caps_and_signatures_are_enforced_before_atomic_publish() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let url = "https://media.example/video";
    let oversized = (Kind::Video.limit() + 1).to_string();
    let result = fetch_with(root, url, Kind::Video, false, &mut |_| {
        Ok(Response::builder()
            .status(200)
            .header("Content-Type", "video/mp4")
            .header("Content-Length", oversized.as_str())
            .body(Body::builder().data([]))
            .unwrap())
    });
    assert!(result.unwrap_err().contains("large"));
    assert!(!root.join("runtime/media/video").exists());

    let bad = fetch_with(
        root,
        "https://cdn.example/not-an-image",
        Kind::Image,
        false,
        &mut |_| Ok(response(200, "image/png", b"not png".to_vec())),
    );
    assert!(bad.unwrap_err().contains("Invalid"));
    assert!(
        fs::read_dir(root.join("runtime/media/image"))
            .map(|mut files| files.next().is_none())
            .unwrap_or(true)
    );
}

#[test]
fn failed_repair_keeps_the_previous_entry_and_total_cache_is_bounded() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let url = "https://cdn.example/image.png";
    let target = cache_path(root, url, Kind::Image).unwrap();
    fs::create_dir_all(target.parent().unwrap()).unwrap();
    fs::write(&target, b"previous corrupt entry").unwrap();
    let result = fetch_with(root, url, Kind::Image, false, &mut |_| {
        Ok(response(200, "image/png", b"also invalid".to_vec()))
    });
    assert!(result.is_err());
    assert_eq!(fs::read(&target).unwrap(), b"previous corrupt entry");

    let occupied = root
        .join("runtime/media/video")
        .join(format!("{}.media", "a".repeat(64)));
    fs::create_dir_all(occupied.parent().unwrap()).unwrap();
    fs::File::create(&occupied)
        .unwrap()
        .set_len(MAX_CACHE)
        .unwrap();
    let image = png();
    let result = fetch_with(
        root,
        "https://cdn.example/another.png",
        Kind::Image,
        false,
        &mut |_| Ok(response(200, "image/png", image.clone())),
    );
    assert_eq!(result.unwrap_err(), "Media cache is full");
    assert_eq!(fs::metadata(occupied).unwrap().len(), MAX_CACHE);
}

#[test]
fn a_corrupt_hit_is_not_used_offline_and_can_be_repaired_online() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let url = "https://cdn.example/image.png";
    let image = png();
    let path = fetch_with(root, url, Kind::Image, false, &mut |_| {
        Ok(response(200, "image/png", image.clone()))
    })
    .unwrap();
    fs::write(&path, b"corrupt").unwrap();
    let calls = Cell::new(0);
    assert!(
        fetch_with(root, url, Kind::Image, true, &mut |_| {
            calls.set(calls.get() + 1);
            unreachable!()
        })
        .is_err()
    );
    assert_eq!(calls.get(), 0);
    assert_eq!(fs::read(&path).unwrap(), b"corrupt");

    assert_eq!(
        fetch_with(root, url, Kind::Image, false, &mut |_| {
            calls.set(calls.get() + 1);
            Ok(response(200, "image/png", image.clone()))
        })
        .unwrap(),
        path
    );
    assert_eq!(calls.get(), 1);
    assert_eq!(fs::read(path).unwrap(), image);
}

#[test]
fn svg_allows_the_namespace_but_rejects_secondary_network_sources() {
    let tmp = tempfile::tempdir().unwrap();
    let safe = br#"<svg xmlns="http://www.w3.org/2000/svg"><path d="M0 0"/></svg>"#;
    let path = fetch_with(
        tmp.path(),
        "https://media.example/safe.svg",
        Kind::Image,
        false,
        &mut |_| Ok(response(200, "image/svg+xml", safe.to_vec())),
    )
    .unwrap();
    assert_eq!(fs::read(path).unwrap(), safe);

    let external = br#"<svg xmlns="http://www.w3.org/2000/svg"><image href = "https://private.example/a.png"/></svg>"#;
    let result = fetch_with(
        tmp.path(),
        "https://media.example/external.svg",
        Kind::Image,
        false,
        &mut |_| Ok(response(200, "image/svg+xml", external.to_vec())),
    );
    assert!(result.unwrap_err().contains("Invalid"));
}

#[test]
fn video_requires_a_complete_local_container_and_rejects_playlists() {
    let tmp = tempfile::tempdir().unwrap();
    let mut mp4 = Vec::new();
    for (name, payload) in [
        (*b"ftyp", b"isom".as_slice()),
        (*b"moov", &[][..]),
        (*b"mdat", &[0][..]),
    ] {
        mp4.extend_from_slice(&u32::try_from(8 + payload.len()).unwrap().to_be_bytes());
        mp4.extend_from_slice(&name);
        mp4.extend_from_slice(payload);
    }
    let path = fetch_with(
        tmp.path(),
        "https://media.example/trailer.mp4?revision=2",
        Kind::Video,
        false,
        &mut |_| Ok(response(200, "video/mp4", mp4.clone())),
    )
    .unwrap();
    assert_eq!(fs::read(path).unwrap(), mp4);

    let playlist = fetch_with(
        tmp.path(),
        "https://media.example/trailer.m3u8",
        Kind::Video,
        false,
        &mut |_| {
            Ok(response(
                200,
                "application/vnd.apple.mpegurl",
                b"#EXTM3U\nhttps://other.example/segment.ts".to_vec(),
            ))
        },
    );
    assert!(playlist.unwrap_err().contains("Invalid"));
}

#[test]
fn url_kind_and_media_types_are_closed_sets() {
    for value in ["icon", "image", "video"] {
        assert!(Kind::parse(value).is_ok());
    }
    assert!(Kind::parse("archive").is_err());
    for denied in [
        "http://cdn.example/a.png",
        "https://user@cdn.example/a.png",
        "https://localhost/a.png",
        "https://host.local/a.png",
        "https://127.0.0.1/a.png",
        "https://[::1]/a.png",
        "https://single/a.png",
        "https://cdn.example:8443/a.png",
        "https://cdn.example/a.png#fragment",
        "https://cdn.example\\@public.example/a.png",
    ] {
        assert!(validated_url(denied).is_err(), "accepted {denied}");
    }
    assert!(validated_url("https://cdn.example/a.png?size=2").is_ok());
}
