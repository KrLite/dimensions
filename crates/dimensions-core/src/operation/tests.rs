use super::*;

#[test]
fn late_and_cross_root_cancellation_cannot_touch_another_attempt() {
    let root = Path::new("preview");
    let first = Operation::begin(root, "archive");
    let second = Operation::begin(root, "archive");
    assert!(!cancel(Path::new("release"), first.id()));
    let old = first.id().to_owned();
    first.run(|| {
        assert!(checkpoint().is_ok());
        let ctx = capture();
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    ctx.run(|| {
                        assert!(cancel(root, &old));
                        assert!(checkpoint().is_err());
                    })
                })
                .join()
                .unwrap();
        });
        assert!(checkpoint().is_err());
        second.run(|| assert!(checkpoint().is_ok()));
        assert!(checkpoint().is_err());
        assert!(commit().is_err());
    });
    drop(first);
    assert!(!cancel(root, &old));
    assert!(checkpoint().is_ok());
    second.run(|| {
        commit().unwrap();
        assert!(!cancel(root, second.id()));
        assert!(checkpoint().is_ok());
    });
}

#[test]
fn launch_context_observes_old_cancellation_but_never_leaks_to_the_next_task() {
    let stop = Arc::new(AtomicBool::new(false));
    with_cancellation(stop.clone(), || {
        assert!(checkpoint().is_ok());
        stop.store(true, Ordering::Release);
        assert_eq!(checkpoint().unwrap_err(), CANCELLED);
    });
    assert!(checkpoint().is_ok());
}

#[test]
fn context_failure_on_a_worker_does_not_replace_its_callers_file_or_reason() {
    let job = Operation::begin(Path::new("test"), "archive");
    job.run(|| {
        stage("transfer", Some("file.jar"));
        let ctx = capture();
        std::thread::spawn(move || {
            ctx.run(|| {
                stage("other", None);
                fail("bad", "foreign")
            })
        })
        .join()
        .unwrap();
        let error = job.failure("https://cdn.invalid/key?secret=example".into());
        assert_eq!(error.file.as_deref(), Some("file.jar"));
        assert_eq!(error.category, "operation");
        assert!(!error.message.contains("secret"));
    });
}
#[test]
fn structured_failures_preserve_the_stage_and_file_but_not_sensitive_details() {
    let op = Operation::begin(Path::new("test"), "mod");
    let error = op.run(|| {
        stage("transfer", Some("mods/Example.jar"));
        fail("timeout", "Download timed out")
    });
    let failure = op.failure(error);
    assert_eq!(failure.category, "timeout");
    assert_eq!(failure.file.as_deref(), Some("mods/Example.jar"));
    assert_eq!(failure.stage, "transfer");
    assert_eq!(failure.message, "Download timed out");
}
