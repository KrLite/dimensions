use super::*;
use crate::accounts::{Accounts, Profile, local_uuid, tests::ACCOUNT_OPERATIONS};
use serde_json::json;

const ID: &str = "0123456789abcdef0123456789abcdef";
const OTHER: &str = "fedcba9876543210fedcba9876543210";
const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn index(root: &Path, entries: &[(&str, &str)]) {
    Accounts {
        profiles: entries
            .iter()
            .map(|&(id, name)| Profile {
                id: id.into(),
                name: name.into(),
            })
            .collect(),
        selected: None,
        ..Default::default()
    }
    .save(root)
    .unwrap();
}

fn png(width: u32, height: u32) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, width, height);
    encoder.set_color(png::ColorType::Rgba);
    let mut writer = encoder.write_header().unwrap();
    writer
        .write_image_data(&vec![127; (width * height * 4) as usize])
        .unwrap();
    writer.finish().unwrap();
    bytes
}

#[test]
fn account_creation_and_every_default_model_survive_reload() {
    let _serial = ACCOUNT_OPERATIONS.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let accounts = crate::accounts::create_local(root, "RandomPlayer".into()).unwrap();
    let id = accounts.selected.unwrap();
    let first = offline_skin(root, &id).unwrap();
    assert!(accounts.skins.contains_key(&id));
    assert!(NAMES.contains(&first.name.as_str()));
    assert_eq!(
        first.slim,
        matches!(first.name.as_str(), "alex" | "efe" | "makena" | "noor")
    );
    assert_eq!(offline_skin(root, &id).unwrap(), first);
    for name in [
        "alex", "ari", "efe", "kai", "makena", "noor", "steve", "sunny", "zuri",
    ] {
        for slim in [false, true] {
            let selected = set_offline_skin(root, &id, name, slim, None).unwrap();
            assert_eq!(selected.name, name);
            assert_eq!(selected.slim, slim);
            assert_eq!(selected.path, None);
            assert_eq!(offline_skin(root, &id).unwrap(), selected);
            assert_eq!(skin(root, &id).unwrap(), None);
        }
    }
}

#[test]
fn preset_arm_widths_match_the_character_artwork() {
    for name in NAMES {
        let slim = !matches!(name, "steve" | "ari" | "kai" | "sunny" | "zuri");
        let expected = Appearance::Default {
            name: name.into(),
            slim,
        };
        assert!(preset(name) == expected, "wrong arm width for {name}");
    }
}

#[test]
fn existing_profiles_keep_their_pixels_and_only_change_the_requested_model() {
    let _serial = ACCOUNT_OPERATIONS.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let id = local_id("Original").unwrap();
    let old = local_id("Old").unwrap();
    index(root, &[(&id, "Original"), (&old, "Old"), (ID, "Player")]);
    let before = offline_skin(root, &old).unwrap();
    assert_eq!(offline_skin(root, &old).unwrap(), before);
    assert!(before.path.is_none());
    let file = root.join(format!("skins/local-{}.png", local_uuid("Original")));
    fs::create_dir(file.parent().unwrap()).unwrap();
    let original = png(64, 32);
    fs::write(&file, &original).unwrap();
    let original_skin = offline_skin(root, &id).unwrap();
    assert_eq!(original_skin.path.as_ref(), Some(&file));
    assert!(!original_skin.slim);
    let custom = set_offline_skin(root, &id, "", true, None).unwrap();
    assert_eq!(custom.path.as_ref(), Some(&file));
    assert!(custom.slim && custom.name.is_empty());
    assert_eq!(fs::read(&file).unwrap(), original);
    assert_eq!(offline_skin(root, &id).unwrap(), custom);
    assert_eq!(offline_skin(root, &old).unwrap(), before);
    let uploaded = root.join("upload.png");
    fs::write(&uploaded, png(64, 64)).unwrap();
    let new = set_offline_skin(root, &id, "", false, Some(&uploaded)).unwrap();
    assert!(!new.slim);
    assert_eq!(fs::read(new.path.as_ref().unwrap()).unwrap(), png(64, 64));
    for result in [
        set_offline_skin(root, &id, "unknown", false, None),
        set_offline_skin(root, &id, "alex", true, Some(&uploaded)),
        set_offline_skin(root, ID, "steve", false, None),
        offline_skin(root, ID),
    ] {
        assert!(result.is_err());
    }
    assert_eq!(offline_skin(root, &id).unwrap(), new);
    set_offline_skin(root, &id, "kai", true, None).unwrap();
    assert_eq!(skin(root, &id).unwrap(), None);
    assert!(set_offline_skin(root, &id, "", false, None).is_err());
    assert_eq!(offline_skin(root, &id).unwrap().name, "kai");
    crate::accounts::select(root, &id, true).unwrap();
    assert!(offline_skin(root, &id).is_err());
    assert!(!list(root).unwrap().skins.contains_key(&id));
    crate::accounts::create_local(root, "Original".into()).unwrap();
    assert!(offline_skin(root, &id).unwrap().path.is_none());
}

#[test]
fn imports_are_owned_by_profile_kind_uuid_and_root() {
    let _serial = ACCOUNT_OPERATIONS.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Dimensions");
    let preview = dir.path().join("Dimensions Preview");
    let first = local_id("Steve").unwrap();
    let second = local_id("Alex").unwrap();
    let online_id = local_uuid("Steve");
    for path in [&root, &preview] {
        index(
            path,
            &[(&first, "Steve"), (&second, "Alex"), (&online_id, "Steve")],
        );
    }
    let source = dir.path().join("skin.png");
    let original = png(64, 32);
    fs::write(&source, &original).unwrap();
    let path = import_skin(&root, &first, &source).unwrap();
    assert_eq!(skin(&root, &first).unwrap().as_ref(), Some(&path));
    assert_eq!(skin(&root, &second).unwrap(), None);
    assert_eq!(skin(&preview, &first).unwrap(), None);
    assert_eq!(
        download::cache_only(true, || skin(&root, &online_id)).unwrap(),
        None
    );
    let modern = png(64, 64);
    fs::write(&source, &modern).unwrap();
    for (base, id) in [(&root, &second), (&preview, &first)] {
        let other = import_skin(base, id, &source).unwrap();
        assert_ne!(other, path);
        assert_eq!(fs::read(other).unwrap(), modern);
    }
    assert_eq!(fs::read(&path).unwrap(), original);
    assert_eq!(import_skin(&root, &first, &source).unwrap(), path);
    fs::remove_file(source).unwrap();
    assert_eq!(fs::read(path).unwrap(), modern);
    index(&root, &[]);
    assert!(skin(&root, &first).is_err());
}

#[test]
fn only_indexed_consistent_offline_identities_can_import() {
    let _serial = ACCOUNT_OPERATIONS.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let id = local_id("Alex").unwrap();
    let source = root.join("skin.png");
    fs::write(&source, png(64, 64)).unwrap();
    index(
        root,
        &[
            (ID, "Player"),
            (&id, "Steve"),
            ("local:../x", "Steve"),
            ("../../x", "Player"),
        ],
    );
    assert!(import_skin(root, ID, &source).is_err());
    for bad in [
        &id[..],
        "local:../x",
        "../../x",
        OTHER,
        &local_id("Steve").unwrap(),
    ] {
        assert!(skin(root, bad).is_err());
        assert!(import_skin(root, bad, &source).is_err());
    }
    assert!(!root.join("skins").exists());
}

#[test]
fn invalid_or_unreadable_sources_leave_previous_pixels_intact() {
    let _serial = ACCOUNT_OPERATIONS.lock().unwrap();
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let id = local_id("Alex").unwrap();
    index(root, &[(&id, "Alex")]);
    let source = root.join("skin.png");
    assert!(import_skin(root, &id, &source).is_err());
    assert!(import_skin(root, &id, root).is_err());
    let valid = png(64, 64);
    fs::write(&source, &valid).unwrap();
    let path = import_skin(root, &id, &source).unwrap();
    let mut broken = valid.clone();
    let idat = broken.windows(4).position(|w| w == b"IDAT").unwrap();
    let len = u32::from_be_bytes(broken[idat - 4..idat].try_into().unwrap()) as usize;
    // Keep a valid chunk checksum but destroy the compressed stream.
    let end = idat + 4 + len;
    broken[idat + 4..end].fill(0);
    let mut crc = flate2::Crc::new();
    crc.update(&broken[idat..end]);
    broken[end..end + 4].copy_from_slice(&crc.sum().to_be_bytes());
    let mut bad_crc = valid.clone();
    bad_crc[end] ^= 1;
    for bytes in [
        Vec::new(),
        png(32, 64),
        png(64, 48),
        png(128, 128),
        broken,
        bad_crc,
        valid[..valid.len() - 1].to_vec(),
        [&valid[..], b"trailing"].concat(),
        vec![0; MAX_SKIN as usize + 1],
    ] {
        fs::write(&source, bytes).unwrap();
        assert!(import_skin(root, &id, &source).is_err());
        assert_eq!(fs::read(&path).unwrap(), valid);
    }
    fs::write(&path, b"not a PNG").unwrap();
    assert!(skin(root, &id).is_err());
    fs::remove_file(&path).unwrap();
    fs::create_dir(&path).unwrap();
    fs::write(&source, valid).unwrap();
    assert!(import_skin(root, &id, &source).is_err());
    assert!(skin(root, &id).is_err());
}

#[cfg(unix)]
#[test]
fn links_cannot_alias_another_preview_or_source() {
    let _serial = ACCOUNT_OPERATIONS.lock().unwrap();
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let id = local_id("Alex").unwrap();
    index(root, &[(&id, "Alex")]);
    let source = root.join("skin.png");
    fs::write(&source, png(64, 32)).unwrap();
    let link = root.join("source-link");
    symlink(&source, &link).unwrap();
    assert!(import_skin(root, &id, &link).is_err());
    let (_, path) = indexed(root, &id).unwrap();
    let cache = path.parent().unwrap();
    symlink(root, cache).unwrap();
    assert!(skin(root, &id).is_err());
    assert!(import_skin(root, &id, &source).is_err());
    fs::remove_file(cache).unwrap();
    fs::create_dir(cache).unwrap();
    symlink(&source, &path).unwrap();
    assert!(skin(root, &id).is_err());
    assert!(import_skin(root, &id, &source).is_err());
    fs::remove_file(&path).unwrap();
    fs::hard_link(&source, &path).unwrap();
    assert!(skin(root, &id).is_err());
}

fn metadata(outer: &str, inner: &str, url: Option<&str>) -> Vec<u8> {
    let textures = match url {
        Some(url) => json!({"SKIN": {"url": url}}),
        None => json!({}),
    };
    let material = json!({"profileId": inner, "textures": textures});
    let value = STANDARD.encode(material.to_string());
    json!({"id": outer, "properties": [
        {"name": "other", "value": "ignored"}, {"name": "textures", "value": value}
    ]})
    .to_string()
    .into_bytes()
}

fn response(data: &[u8]) -> Result<Response<Body>, ureq::Error> {
    Ok(Response::new(Body::builder().data(data)))
}

#[test]
fn official_texture_refresh_offline_reuse_and_revert_to_default() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    index(root, &[(ID, "Player")]);
    let (_, path) = indexed(root, ID).unwrap();
    let profile = format!("https://sessionserver.mojang.com/session/minecraft/profile/{ID}");
    let cdn = format!("textures.minecraft.net/texture/{HASH}");
    for (scheme, height) in [("http", 32), ("https", 64)] {
        let bytes = png(64, height);
        let result = online(path.clone(), ID, &|url| {
            if url == profile {
                response(&metadata(ID, ID, Some(&format!("{scheme}://{cdn}"))))
            } else {
                assert_eq!(url, format!("https://{cdn}"));
                response(&bytes)
            }
        });
        assert_eq!(result.unwrap().as_ref(), Some(&path));
        assert_eq!(fs::read(&path).unwrap(), bytes);
    }
    network::save(
        root,
        network::Settings {
            offline: true,
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(
        network::with_settings(root, || skin(root, ID))
            .unwrap()
            .as_ref(),
        Some(&path)
    );
    assert_eq!(
        online(path.clone(), ID, &|_| response(&metadata(ID, ID, None))).unwrap(),
        None
    );
    assert_eq!(
        network::with_settings(root, || skin(root, ID)).unwrap(),
        None
    );
}

#[test]
fn rejects_wrong_profile_untrusted_urls_and_malformed_metadata_before_cdn() {
    let cdn = format!("https://textures.minecraft.net/texture/{HASH}");
    let mut invalid = vec![
        metadata(OTHER, ID, Some(&cdn)),
        metadata(ID, OTHER, Some(&cdn)),
        json!({"id": ID, "properties": []}).to_string().into_bytes(),
        json!({"id": ID, "properties": [{"name": "textures", "value": "!"}]})
            .to_string()
            .into_bytes(),
        vec![0; 64 * 1024 + 1],
    ];
    for url in [
        format!("https://textures.minecraft.net.evil.test/texture/{HASH}"),
        format!("https://textures.minecraft.net@evil.test/texture/{HASH}"),
        format!("https://textures.minecraft.net:443/texture/{HASH}"),
        format!("https://textures.minecraft.net/other/../texture/{HASH}"),
        format!("{cdn}?redirect=1"),
        format!("{cdn}#fragment"),
        format!("{cdn}/extra"),
        "https://textures.minecraft.net/texture/abc".into(),
    ] {
        invalid.push(metadata(ID, ID, Some(&url)));
    }
    for body in invalid {
        assert!(
            current(ID, &|url| {
                assert!(url.starts_with("https://sessionserver.mojang.com/"));
                response(&body)
            })
            .is_err()
        );
    }
}

#[test]
fn redirect_and_bad_downloads_only_fall_back_to_decodable_cache() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("skin.png");
    let valid = png(64, 32);
    fs::write(&path, &valid).unwrap();
    let cdn = format!("https://textures.minecraft.net/texture/{HASH}");
    let profile = metadata(ID, ID, Some(&cdn));
    for failure in ["session", "texture", "oversize", "bad png"] {
        let result = online(path.clone(), ID, &|url| {
            if failure != "session" && url != cdn {
                return response(&profile);
            }
            match failure {
                "oversize" => response(&vec![0; MAX_SKIN as usize + 1]),
                "bad png" => response(b"bad"),
                _ => Ok(Response::builder()
                    .status(302)
                    .header("Location", "https://evil.test/")
                    .body(Body::builder().data(&valid[..]))?),
            }
        });
        assert_eq!(result.unwrap().as_ref(), Some(&path));
        assert_eq!(fs::read(&path).unwrap(), valid);
    }
    fs::write(&path, b"corrupt").unwrap();
    assert!(online(path.clone(), ID, &|_| response(b"invalid")).is_err());
    fs::remove_file(&path).unwrap();
    assert_eq!(online(path, ID, &|_| response(b"invalid")).unwrap(), None);
}
