use super::*;
use crate::{
    library,
    library::{Loader, PlayedTarget, settlement},
    runtime, server_book, world_index,
};
use std::fs;

fn create(root: &Path, name: &str) -> library::Instance {
    library::create(
        &root.join("instances"),
        name.into(),
        "1.20.1".into(),
        Loader::Vanilla,
    )
    .unwrap()
}

fn settle(root: &Path, row: &library::Instance, at: u64, target: Option<PlayedTarget>) {
    settlement::record(
        &root.join("instances"),
        &row.id,
        settlement::Key {
            completed_at: at,
            attempt: format!("attempt-{at}"),
        },
        target,
    )
    .unwrap();
}

fn account(root: &Path, name: &str) -> String {
    let path = root.join("accounts.json");
    let mut value = fs::read(&path)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .unwrap_or_else(|| serde_json::json!({"profiles": [], "selected": null}));
    let id = format!("local:{name}");
    value["profiles"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"id": id, "name": name}));
    value["selected"] = id.clone().into();
    fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
    id
}

fn select_account(root: &Path, id: &str) {
    let path = root.join("accounts.json");
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    value["selected"] = id.into();
    fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
}

#[test]
fn pinned_active_instance_wins_without_rewriting_success_history() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let pinned = create(root, "Pinned");
    let recent = create(root, "Recent");
    settle(root, &recent, 40, None);
    library::update(
        &root.join("instances"),
        &pinned.id,
        pinned.name.clone(),
        pinned.memory_mb,
        false,
        true,
    )
    .unwrap();
    let before = library::lookup(&root.join("instances"), &recent.id).unwrap();

    let chosen = select(root).unwrap().unwrap();
    assert_eq!(chosen.instance_id, pinned.id);
    assert_eq!(chosen.destination, Destination::Instance);
    let after = library::lookup(&root.join("instances"), &recent.id).unwrap();
    assert_eq!(after.last_played, before.last_played);
    assert_eq!(after.last_target, before.last_target);
}

#[test]
fn recent_target_requires_positive_evidence_and_unavailable_targets_degrade() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let row = create(root, "Recent");
    let missing = PlayedTarget::World("deadbeef-deadbeef-deadbeefdeadbeef".into());
    settle(root, &row, 10, Some(missing));
    assert_eq!(
        select(root).unwrap().unwrap().destination,
        Destination::Instance
    );

    let game = runtime::game_dir(root, &row.id).unwrap();
    let save = game.join("saves/Valley");
    fs::create_dir_all(&save).unwrap();
    fs::write(save.join("level.dat"), b"world").unwrap();
    let world = world_index::list(root, std::slice::from_ref(&row))
        .unwrap()
        .pop()
        .unwrap();
    settle(root, &row, 20, Some(PlayedTarget::World(world.id.clone())));
    assert_eq!(
        select(root).unwrap().unwrap().destination,
        Destination::World {
            world_id: world.id.clone()
        }
    );

    fs::remove_dir_all(save).unwrap();
    assert_eq!(
        select(root).unwrap().unwrap().destination,
        Destination::Instance
    );
}

#[test]
fn corrupt_server_book_never_blocks_home_selection() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let row = create(root, "Recent");
    let account = account(root, "PlayerOne");
    let server = server_book::save(
        root,
        None,
        "Home".into(),
        "EXAMPLE.COM:25565".into(),
        Some(row.id.clone()),
        Some(account),
    )
    .unwrap();
    settle(
        root,
        &row,
        10,
        Some(PlayedTarget::Server {
            id: server.id,
            address: server.address,
        }),
    );
    fs::write(root.join("server-book.json"), b"not json").unwrap();

    let chosen = select(root).unwrap().unwrap();
    assert_eq!(chosen.instance_id, row.id);
    assert_eq!(chosen.destination, Destination::Instance);
}

#[test]
fn click_revalidation_rejects_changed_address_and_default_account() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let row = create(root, "Recent");
    let first = account(root, "PlayerOne");
    let second = account(root, "PlayerTwo");
    select_account(root, &first);
    let server = server_book::save(
        root,
        None,
        "Home".into(),
        "example.com".into(),
        Some(row.id.clone()),
        Some(first.clone()),
    )
    .unwrap();
    settle(
        root,
        &row,
        10,
        Some(PlayedTarget::Server {
            id: server.id.clone(),
            address: server.address.clone(),
        }),
    );

    let stale_address = select(root).unwrap().unwrap();
    assert_eq!(stale_address.name.as_deref(), Some("Home"));
    assert_eq!(revalidate(root, &stale_address).unwrap(), stale_address);
    server_book::save(
        root,
        Some(&server.id),
        server.name.clone(),
        "other.example".into(),
        Some(row.id.clone()),
        Some(first.clone()),
    )
    .unwrap();
    assert!(revalidate(root, &stale_address).is_err());

    let edited = server_book::save(
        root,
        Some(&server.id),
        server.name,
        server.address,
        Some(row.id.clone()),
        Some(first),
    )
    .unwrap();
    settle(
        root,
        &row,
        20,
        Some(PlayedTarget::Server {
            id: edited.id.clone(),
            address: edited.address.clone(),
        }),
    );
    let stale_account = select(root).unwrap().unwrap();
    server_book::save(
        root,
        Some(&edited.id),
        edited.name,
        edited.address,
        Some(row.id),
        Some(second),
    )
    .unwrap();
    assert!(revalidate(root, &stale_account).is_err());
}

#[test]
fn click_revalidation_rejects_stale_archived_and_development_references() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let row = create(root, "Recent");
    account(root, "PlayerOne");
    settle(root, &row, 10, None);
    let stale = select(root).unwrap().unwrap();
    library::batch_archive(&root.join("instances"), std::slice::from_ref(&row.id), true).unwrap();
    assert!(revalidate(root, &stale).is_err());

    let other = create(root, "Other");
    settle(root, &other, 20, None);
    let development = select(root).unwrap().unwrap();
    let path = root.join("instances").join(format!("{}.json", other.id));
    let mut value: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    value["development"] = true.into();
    fs::write(path, serde_json::to_vec(&value).unwrap()).unwrap();
    assert!(revalidate(root, &development).is_err());
}
