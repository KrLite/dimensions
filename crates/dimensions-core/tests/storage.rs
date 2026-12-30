use dimensions_core::{library, preferences::storage, runtime::instance_lock};
use std::path::Path;

// Keep lock lifetime assertions in a process that does not spawn children.
// On Darwin a concurrent spawn can briefly retain another thread's open files.
#[test]
fn relocation_excludes_publishers_without_serializing_clients() {
    let tmp = tempfile::tempdir().unwrap();
    let a = storage(tmp.path(), false).unwrap();
    let b = storage(tmp.path(), false).unwrap();
    assert!(storage(tmp.path(), true).is_err());
    drop((a, b));
    let _moving = storage(tmp.path(), true).unwrap();
    assert!(storage(tmp.path(), false).is_err());
}

#[test]
fn separate_instances_can_run_but_not_twice() {
    fn create_instance(root: &Path) -> String {
        library::create(
            &root.join("instances"),
            "Game".into(),
            "26.3".into(),
            library::Loader::Vanilla,
        )
        .unwrap()
        .id
    }

    let root = tempfile::tempdir().unwrap();
    let first = create_instance(root.path());
    let second = create_instance(root.path());
    let guard = instance_lock(root.path(), &first).unwrap();
    assert!(instance_lock(root.path(), &first).is_err());
    assert!(instance_lock(root.path(), &second).is_ok());
    drop(guard);
    assert!(instance_lock(root.path(), &first).is_ok());
}
