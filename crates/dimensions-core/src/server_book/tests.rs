use super::*;
use flate2::{Compression, write::GzEncoder};
use std::{io::Write, path::PathBuf};

fn instance(root: &Path, name: &str) -> library::Instance {
    library::create(
        &root.join("instances"),
        name.into(),
        "1.21.11".into(),
        library::Loader::Vanilla,
    )
    .unwrap()
}

fn profiles(root: &Path, names: &[&str]) -> Vec<String> {
    let ids: Vec<_> = names
        .iter()
        .map(|name| format!("local:{}", accounts::local_uuid(name)))
        .collect();
    let profiles: Vec<_> = names
        .iter()
        .zip(&ids)
        .map(|(name, id)| accounts::Profile {
            id: id.clone(),
            name: name.to_string(),
        })
        .collect();
    let index = serde_json::json!({"profiles":profiles,"selected":ids.first()});
    fs::write(
        root.join("accounts.json"),
        serde_json::to_vec(&index).unwrap(),
    )
    .unwrap();
    ids
}

fn nbt(rows: &[(&[u8], &str, bool)]) -> Vec<u8> {
    let mut bytes = b"\x0a\0\0\x01\0\x01x\x01\x09\0\x07servers\x0a".to_vec();
    bytes.extend((rows.len() as i32).to_be_bytes());
    for &(name, ip, hidden) in rows {
        bytes.extend(b"\x08\0\x04name");
        bytes.extend((name.len() as u16).to_be_bytes());
        bytes.extend(name);
        bytes.extend(b"\x07\0\x04icon\0\0\0\x03abc\x08\0\x02ip");
        bytes.extend((ip.len() as u16).to_be_bytes());
        bytes.extend(ip.as_bytes());
        bytes.extend(b"\x01\0\x06hidden");
        bytes.extend([u8::from(hidden), 0]);
    }
    bytes.push(0);
    bytes
}

fn install(games: &Path, row: &library::Instance, bytes: &[u8]) -> PathBuf {
    let game = games.join(&row.id);
    fs::create_dir_all(&game).unwrap();
    let path = game.join("servers.dat");
    fs::write(&path, bytes).unwrap();
    path
}

#[test]
fn read_only_discovery_uses_configured_games_and_deduplicates_sources() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let mut rows = vec![
        instance(root, "A"),
        instance(root, "B"),
        instance(root, "Empty"),
    ];
    assert!(list(root, &rows).unwrap().is_empty());
    assert!(!root.join("games").exists());
    let games = root.join("custom");
    let prefs = preferences::Preferences {
        games: games.to_str().unwrap().into(),
        ..Default::default()
    };
    fs::write(
        root.join("preferences.json"),
        serde_json::to_vec(&prefs).unwrap(),
    )
    .unwrap();
    let raw = nbt(&[
        (b"One", " PLAY.example:25565 ", false),
        (b"Duplicate", "play.example", false),
        (
            b"Lake \xed\xa1\x80\xed\xb0\x80",
            "[2001:0db8::1]:00042",
            false,
        ),
        (b"Private", "hidden.example", true),
        (b"Invalid", "https://bad.example", false),
    ]);
    let a = install(&games, &rows[0], &raw);
    let mut zip = GzEncoder::new(Vec::new(), Compression::fast());
    zip.write_all(&nbt(&[
        (b"Two", "play.EXAMPLE", false),
        (b"Other port", "play.example:42", false),
    ]))
    .unwrap();
    let compressed = zip.finish().unwrap();
    let b = install(&games, &rows[1], &compressed);
    let entries = list(root, &rows).unwrap();
    let mut ids = [rows[0].id.as_str(), rows[1].id.as_str()];
    ids.sort();
    assert_eq!(
        entries
            .iter()
            .map(|s| s.address.as_str())
            .collect::<Vec<_>>(),
        ["[2001:db8::1]:42", "play.example", "play.example:42"]
    );
    assert_eq!(entries[0].name, "Lake \u{20000}");
    assert_eq!(entries[1].sources, ids);
    assert_eq!(entries[2].sources, [rows[1].id.as_str()]);
    assert!(
        entries
            .iter()
            .all(|s| s.online.is_none() && s.instance_id.is_none() && s.account_id.is_none())
    );
    assert!(!games.join(&rows[2].id).exists());
    rows.reverse();
    assert_eq!(list(root, &rows).unwrap(), entries);
    assert_eq!(fs::read(a).unwrap(), raw);
    assert_eq!(fs::read(b).unwrap(), compressed);
    for file in ["games", FILE, ".server-book.lock", "accounts.json"] {
        assert!(!root.join(file).exists());
    }
}

#[test]
fn skips_archived_development_quarantined_and_broken_sources() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let games = root.join("games");
    let archived = instance(root, "Archived");
    library::batch_archive(
        &root.join("instances"),
        std::slice::from_ref(&archived.id),
        true,
    )
    .unwrap();
    let player = instance(root, "Player");
    let damaged = instance(root, "Damaged");
    fs::create_dir(root.join("development")).unwrap();
    for (row, marker) in [
        (
            &player,
            format!(
                r#"{{"id":"{}","player":"Player","server":null}}"#,
                player.id
            ),
        ),
        (&damaged, "{".into()),
    ] {
        fs::write(
            root.join("development").join(format!("{}.json", row.id)),
            marker,
        )
        .unwrap();
    }
    let regular = instance(root, "Regular");
    let broken = instance(root, "Broken");
    let bytes = nbt(&[(b"Game", "127.0.0.1", false)]);
    for row in [&regular, &archived, &player, &damaged] {
        install(&games, row, &bytes);
    }
    let rows = library::list(&root.join("instances")).unwrap();
    for invalid in [
        &bytes[..bytes.len() - 1],
        b"\x0a\0\0\x09\0\x07servers\x0a\x7f\xff\xff\xff\0",
        b"bad",
    ] {
        install(&games, &broken, invalid);
        let entries = list(root, &rows).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].sources, [regular.id.as_str()]);
    }
    for row in [archived, player, damaged] {
        assert!(
            save(
                root,
                None,
                "Test".into(),
                "test.example".into(),
                Some(row.id),
                None
            )
            .is_err()
        );
    }
}

#[test]
fn cleared_defaults_stay_empty_and_removed_bookmarks_do_not_hide_future_sources() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let rows = [instance(root, "A")];
    let ids = profiles(root, &["Tester"]);
    let entry = save(
        root,
        None,
        "A".into(),
        "one.example".into(),
        Some(rows[0].id.clone()),
        Some(ids[0].clone()),
    )
    .unwrap();
    save(
        root,
        Some(&entry.id),
        "B".into(),
        "two.example".into(),
        None,
        None,
    )
    .unwrap();
    let cleared = list(root, &rows).unwrap().pop().unwrap();
    assert!(cleared.instance_id.is_none() && cleared.account_id.is_none());
    assert!(resolve(root, &entry.id, None, None).is_err());
    remove(root, &entry.id).unwrap();
    install(
        &root.join("games"),
        &rows[0],
        &nbt(&[
            (b"One", "one.example", false),
            (b"Two", "two.example", false),
        ]),
    );
    assert_eq!(list(root, &rows).unwrap().len(), 2);
}

#[test]
fn native_edits_removals_and_readds_are_app_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let rows = [instance(root, "A"), instance(root, "B")];
    let bytes = nbt(&[(b"Original", "play.example", false)]);
    let files = rows
        .each_ref()
        .map(|row| install(&root.join("games"), row, &bytes));
    let id = list(root, &rows).unwrap().pop().unwrap().id;
    let accounts = profiles(root, &["Tester"]);
    assert!(
        resolve(root, &id, None, None)
            .unwrap_err()
            .contains("instance")
    );
    assert!(
        resolve(root, &id, Some(&rows[0].id), None)
            .unwrap_err()
            .contains("account")
    );
    assert_eq!(
        resolve(root, &id, Some(&rows[0].id), Some(&accounts[0]))
            .unwrap()
            .address,
        "play.example"
    );
    assert!(!root.join(FILE).exists());
    let save_as = |id: Option<&str>, address: &str| {
        save(
            root,
            id,
            "  Renamed  ".into(),
            address.into(),
            Some(rows[1].id.clone()),
            Some(accounts[0].clone()),
        )
    };
    assert!(save_as(None, "PLAY.example:25565").is_err());
    let edited = save_as(Some(&id), "PLAY.example:25565").unwrap();
    assert_eq!(edited.id, id);
    assert_eq!(edited.name, "Renamed");
    assert_eq!(edited.sources.len(), 2);
    assert_eq!(list(root, &rows).unwrap(), [edited]);
    let moved = save_as(Some(&id), "new.example").unwrap();
    assert!(moved.sources.is_empty());
    assert_eq!(list(root, &rows).unwrap(), [moved]);
    let restored = save_as(None, "play.example").unwrap();
    assert_ne!(restored.id, id);
    assert_eq!(restored.sources.len(), 2);
    assert!(save_as(Some(&id), "play.example").is_err());
    assert_eq!(
        resolve(root, &id, None, None).unwrap().address,
        "new.example"
    );
    remove(root, &id).unwrap();
    remove(root, &restored.id).unwrap();
    assert!(remove(root, &restored.id).is_err());
    assert!(list(root, &rows).unwrap().is_empty());
    assert!(resolve(root, &id, Some(&rows[0].id), Some(&accounts[0])).is_err());
    for file in files {
        assert_eq!(fs::read(&file).unwrap(), bytes);
        assert_eq!(fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
    }
}

#[test]
fn retries_pin_identity_and_invalid_overrides_never_fall_back() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let a = instance(root, "A");
    let b = instance(root, "B");
    let ids = profiles(root, &["PlayerOne", "PlayerTwo"]);
    let entry = save(
        root,
        None,
        "Game".into(),
        "localhost:25565".into(),
        Some(a.id.clone()),
        Some(ids[0].clone()),
    )
    .unwrap();
    let id = &entry.id;
    let target = resolve(root, id, None, None).unwrap();
    assert_eq!(
        target,
        Target {
            instance_id: a.id.clone(),
            account_id: ids[0].clone(),
            address: "localhost".into()
        }
    );
    let saved = fs::read_to_string(root.join(FILE)).unwrap();
    assert!(!saved.contains("PlayerOne") && !saved.contains(&ids[1]));
    assert!(
        save(
            root,
            Some(id),
            "Game".into(),
            "localhost".into(),
            None,
            Some("Bearer test-secret".into())
        )
        .is_err()
    );
    assert!(resolve(root, id, None, Some("missing")).is_err());
    assert!(resolve(root, id, Some("missing"), None).is_err());
    let attempt = resolve(root, id, Some(&b.id), Some(&ids[1])).unwrap();
    assert_eq!(attempt.instance_id, b.id);
    assert_eq!(attempt.account_id, ids[1]);
    profiles(root, &["PlayerTwo", "PlayerOne"]);
    let index = fs::read(root.join("accounts.json")).unwrap();
    assert_eq!(resolve(root, id, None, None).unwrap(), target);
    assert_eq!(fs::read(root.join("accounts.json")).unwrap(), index);
    profiles(root, &["PlayerTwo"]);
    assert!(
        resolve(root, id, None, None)
            .unwrap_err()
            .contains("account")
    );
    assert!(
        resolve(
            root,
            id,
            Some(&target.instance_id),
            Some(&target.account_id)
        )
        .is_err()
    );
    library::batch_archive(&root.join("instances"), std::slice::from_ref(&a.id), true).unwrap();
    assert!(
        resolve(root, id, None, Some(&ids[1]))
            .unwrap_err()
            .contains("instance")
    );
    assert_eq!(
        resolve(
            root,
            id,
            Some(&attempt.instance_id),
            Some(&attempt.account_id)
        )
        .unwrap(),
        attempt
    );
    assert_eq!(fs::read_to_string(root.join(FILE)).unwrap(), saved);
    assert_eq!(list(root, &[]).unwrap(), [entry]);
    assert!(!root.join("games").exists());
}

#[test]
fn rejects_invalid_addresses_and_does_not_replace_corrupt_book() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let add = |address: &str| save(root, None, "Game".into(), address.into(), None, None);
    for bad in [
        "",
        "--demo",
        "host:0",
        "host:65536",
        "host/path",
        "user@host",
        "[::1]:",
        "one two",
        "not..valid",
    ] {
        assert!(add(bad).is_err(), "{bad}");
    }
    assert!(!root.join(FILE).exists());
    assert_eq!(add("[::1]:25565").unwrap().address, "[::1]");
    assert!(add("[0:0:0:0:0:0:0:1]").is_err());
    fs::write(root.join(FILE), b"{").unwrap();
    assert!(list(root, &[]).is_err());
    assert!(add("localhost").is_err());
    assert_eq!(fs::read(root.join(FILE)).unwrap(), b"{");
}

#[cfg(unix)]
#[test]
fn never_follows_links_into_another_game() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let rows = [
        instance(root, "Real"),
        instance(root, "Link"),
        instance(root, "Other"),
    ];
    let games = root.join("games");
    let path = install(&games, &rows[0], &nbt(&[(b"Real", "localhost", false)]));
    symlink(path.parent().unwrap(), games.join(&rows[1].id)).unwrap();
    fs::create_dir(games.join(&rows[2].id)).unwrap();
    symlink(path, games.join(&rows[2].id).join("servers.dat")).unwrap();
    let entry = list(root, &rows).unwrap().pop().unwrap();
    assert_eq!(entry.sources, [rows[0].id.as_str()]);
    remove(root, &entry.id).unwrap();
    assert!(list(root, &rows).unwrap().is_empty());
}
