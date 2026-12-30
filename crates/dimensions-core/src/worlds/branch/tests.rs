use super::*;
use std::{
    fs,
    sync::{Arc, atomic::AtomicBool},
};

fn game(root: &Path, name: &str) -> PathBuf {
    let game = root.join(name);
    fs::create_dir_all(&game).unwrap();
    game
}

fn world(game: &Path, folder: &str, value: &str) -> PathBuf {
    let world = game.join("saves").join(folder);
    fs::create_dir_all(world.join("region")).unwrap();
    fs::write(world.join("level.dat"), format!("level-{value}")).unwrap();
    fs::write(world.join("region/r.0.0.mca"), value).unwrap();
    world
}

fn choice<'a>(choices: &'a [Choice], folder: &str) -> &'a Choice {
    choices
        .iter()
        .find(|choice| choice.folder == folder)
        .unwrap()
}

#[test]
fn zero_selection_does_not_require_or_create_saves_and_one_selection_is_isolated() {
    let tmp = tempfile::tempdir().unwrap();
    let missing_source = tmp.path().join("missing-source");
    let child = game(tmp.path(), "empty-child");
    assert!(options(&missing_source).unwrap().is_empty());
    let empty = capture(&missing_source, &[], &[]).unwrap();
    assert!(empty.copy_to(&child).unwrap().is_empty());
    assert!(!child.join("saves").exists());
    assert!(verify_copies(&child, &[]).unwrap().is_empty());

    let source = game(tmp.path(), "source");
    let selected = world(&source, "世界 A", "selected");
    let untouched = world(&source, "World B", "untouched");
    fs::write(selected.join("session.lock"), "stale").unwrap();
    let choices = options(&source).unwrap();
    assert_eq!(choices.len(), 2);
    assert!(choices.windows(2).all(|rows| rows[0].id < rows[1].id));
    let selected_choice = choice(&choices, "世界 A").clone();
    let selection = capture(&source, &choices, std::slice::from_ref(&selected_choice.id)).unwrap();
    let child = game(tmp.path(), "selected-child");
    fs::write(child.join("options.txt"), "environment").unwrap();
    let receipts = selection.copy_to(&child).unwrap();
    assert_eq!(receipts.len(), 1);
    assert_eq!(receipts[0].source_id, selected_choice.id);
    assert_eq!(receipts[0].folder, "世界 A");
    assert_ne!(receipts[0].source_id, receipts[0].child_id);
    assert!(!child.join("saves/世界 A/session.lock").exists());
    assert!(!child.join("saves/World B").exists());
    assert_eq!(
        fs::read_to_string(untouched.join("region/r.0.0.mca")).unwrap(),
        "untouched"
    );
    assert_eq!(
        verify_copies(&child, &receipts).unwrap(),
        vec![child.join("saves/世界 A")]
    );
    selection.verify().unwrap();
}

#[test]
fn capture_rejects_unknown_duplicate_changed_and_busy_selected_worlds_only() {
    let tmp = tempfile::tempdir().unwrap();
    let source = game(tmp.path(), "source");
    let first = world(&source, "First", "first");
    let busy = world(&source, "Busy", "busy");
    fs::write(busy.join("session.lock"), "lock").unwrap();
    let choices = options(&source).unwrap();
    let first_id = choice(&choices, "First").id.clone();
    let busy_id = choice(&choices, "Busy").id.clone();

    assert!(capture(&source, &choices, &["unknown".into()]).is_err());
    assert!(capture(&source, &choices, &[first_id.clone(), first_id.clone()]).is_err());

    fs::write(first.join("region/r.0.0.mca"), "changed").unwrap();
    assert!(capture(&source, &choices, std::slice::from_ref(&first_id)).is_err());
    fs::write(first.join("region/r.0.0.mca"), "first").unwrap();

    let native = super::super::lock_session(&busy.join("session.lock"))
        .unwrap()
        .unwrap();
    let selected = capture(&source, &choices, std::slice::from_ref(&first_id)).unwrap();
    selected.verify().unwrap();
    assert!(capture(&source, &choices, std::slice::from_ref(&busy_id)).is_err());
    drop(native);
}

#[test]
fn capture_rejects_links_and_copy_cancellation_never_publishes() {
    let tmp = tempfile::tempdir().unwrap();
    let source = game(tmp.path(), "source");
    let linked = world(&source, "Linked", "content");
    let choices = options(&source).unwrap();
    let id = choices[0].id.clone();
    fs::hard_link(linked.join("region/r.0.0.mca"), linked.join("alias.mca")).unwrap();
    assert!(capture(&source, &choices, std::slice::from_ref(&id)).is_err());
    fs::remove_file(linked.join("alias.mca")).unwrap();

    let choices = options(&source).unwrap();
    let selection = capture(&source, &choices, &[choices[0].id.clone()]).unwrap();
    let child = game(tmp.path(), "child");
    let cancelled = Arc::new(AtomicBool::new(true));
    let result = operation::with_cancellation(cancelled, || selection.copy_to(&child));
    assert_eq!(result.unwrap_err(), operation::CANCELLED);
    assert!(!child.join("saves").exists());
}

#[test]
fn verification_rejects_level_or_directory_replacement_and_extra_worlds() {
    let tmp = tempfile::tempdir().unwrap();
    let source = game(tmp.path(), "source");
    world(&source, "Valley", "original");
    let choices = options(&source).unwrap();
    let selection = capture(&source, &choices, &[choices[0].id.clone()]).unwrap();
    let child = game(tmp.path(), "child");
    let receipts = selection.copy_to(&child).unwrap();
    let copied = child.join("saves/Valley");

    let level = fs::read(copied.join("level.dat")).unwrap();
    fs::remove_file(copied.join("level.dat")).unwrap();
    fs::write(copied.join("level.dat"), level).unwrap();
    assert!(verify_copies(&child, &receipts).is_err());

    let child = game(tmp.path(), "extra-child");
    let receipts = selection.copy_to(&child).unwrap();
    world(&child, "Injected", "external");
    assert!(verify_copies(&child, &receipts).is_err());

    fs::remove_dir_all(child.join("saves/Injected")).unwrap();
    let copied = child.join("saves/Valley");
    let old = copied.with_file_name("old");
    fs::rename(&copied, &old).unwrap();
    fs::create_dir(&copied).unwrap();
    for name in ["level.dat", "region"] {
        let from = old.join(name);
        let to = copied.join(name);
        if from.is_dir() {
            fs::create_dir(&to).unwrap();
            fs::copy(from.join("r.0.0.mca"), to.join("r.0.0.mca")).unwrap();
        } else {
            fs::copy(from, to).unwrap();
        }
    }
    assert!(verify_copies(&child, &receipts).is_err());
}

#[test]
fn source_changes_after_capture_block_copy_and_oversized_estimates_are_bounded() {
    let tmp = tempfile::tempdir().unwrap();
    let source = game(tmp.path(), "source");
    let original = world(&source, "Valley", "original");
    let choices = options(&source).unwrap();
    let selection = capture(&source, &choices, &[choices[0].id.clone()]).unwrap();
    fs::write(original.join("region/r.0.0.mca"), "external change").unwrap();
    assert!(selection.verify().is_err());
    let child = game(tmp.path(), "child");
    assert!(selection.copy_to(&child).is_err());
    assert!(!child.join("saves").exists());

    let huge_source = game(tmp.path(), "huge-source");
    let huge = world(&huge_source, "Huge", "small");
    fs::File::options()
        .write(true)
        .open(huge.join("region/r.0.0.mca"))
        .unwrap()
        .set_len(MAX_COPY_BYTES + 1)
        .unwrap();
    assert!(options(&huge_source).unwrap_err().contains("too large"));
}
