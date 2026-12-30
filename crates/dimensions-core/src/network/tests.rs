use super::*;
use crate::{download, loader_catalog, manifest, modrinth, mods, pack};
use std::{sync::atomic::AtomicBool, thread};
use ureq::ProxyProtocol;

#[test]
fn media_resolver_only_accepts_public_or_tls_authenticated_tun_addresses() {
    for denied in [
        "0.0.0.0",
        "10.0.0.1",
        "100.64.0.1",
        "127.0.0.1",
        "169.254.1.1",
        "172.16.0.1",
        "192.168.0.1",
        "192.0.2.1",
        "198.51.100.1",
        "203.0.113.1",
        "224.0.0.1",
        "::1",
        "fc00::1",
        "fe80::1",
        "2001:db8::1",
    ] {
        assert!(!public_ip(denied.parse().unwrap()), "accepted {denied}");
    }
    for allowed in ["1.1.1.1", "198.18.0.1", "2606:4700:4700::1111"] {
        assert!(public_ip(allowed.parse().unwrap()), "rejected {allowed}");
    }
}

fn settings(proxy: &str, offline: bool) -> Settings {
    Settings {
        proxy: proxy.into(),
        offline,
    }
}

#[test]
fn roots_keep_distinct_routes_and_requests_keep_their_snapshot() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join("a");
    let b = tmp.path().join("b");
    assert_eq!(load(&a).unwrap(), settings("", false));
    assert!(!a.exists());
    save(&a, settings("http://127.0.0.1:8080", false)).unwrap();
    save(&b, settings("direct", false)).unwrap();
    with_settings(&a, || {
        save(&a, settings("https://proxy.example:8443/", false))?;
        let builder = builder();
        thread::scope(|scope| {
            scope.spawn(|| {
                assert!(metadata_agent().config().proxy() == Proxy::try_from_env().as_ref());
                with_settings(&b, || {
                    assert!(pack::agent().config().proxy().is_none());
                    let config = builder.build();
                    let proxy = config.proxy().unwrap();
                    assert_eq!(proxy.protocol(), ProxyProtocol::Http);
                    assert_eq!((proxy.host(), proxy.port()), ("127.0.0.1", 8080));
                    Ok(())
                })
                .unwrap();
            });
        });
        let inner = with_settings(&b, || {
            assert!(metadata_agent().config().proxy().is_none());
            Err::<(), _>("cancelled".into())
        });
        assert!(inner.is_err());
        assert_eq!(pack::agent().config().proxy().unwrap().port(), 8080);
        Ok(())
    })
    .unwrap();
    with_settings(&a, || {
        for agent in [metadata_agent(), pack::agent()] {
            let config = agent.config();
            let proxy = config.proxy().unwrap();
            assert_eq!(proxy.protocol(), ProxyProtocol::Https);
            assert_eq!((proxy.host(), proxy.port()), ("proxy.example", 8443));
            assert!(config.https_only());
            assert_eq!(config.max_redirects(), 0);
        }
        Ok(())
    })
    .unwrap();
    save(&b, settings("system", false)).unwrap();
    with_settings(&b, || {
        assert!(pack::agent().config().proxy() == Proxy::try_from_env().as_ref());
        Ok(())
    })
    .unwrap();
}

#[test]
fn invalid_input_never_replaces_settings_or_exposes_credentials() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let original = settings("http://[::1]:8123", true);
    save(root, original.clone()).unwrap();
    for invalid in [
        "proxy:8080",
        "socks5://proxy:8080",
        "https://secret@proxy",
        "http://user:secret@proxy:8080",
        "http://@proxy",
        "http:secret@proxy://host",
        "http://secret%40proxy",
        "http:///proxy",
        "http://proxy:",
        "http://proxy:0",
        "http://proxy:65536",
        "http://pro\nxy",
        "http://proxy\\secret",
        "http://proxy/secret/..",
        "https://proxy?key=secret",
        "http://proxy#secret",
    ] {
        let error = save(root, settings(invalid, false)).unwrap_err();
        assert!(!error.contains("secret"));
    }
    assert_eq!(load(root).unwrap(), original);
    for data in [
        r#"{"proxy":"https://name:secret@proxy","offline":true}"#,
        r#"{"proxy":"direct","offline":"secret"}"#,
    ] {
        fs::write(root.join(FILE), data).unwrap();
        assert!(!load(root).unwrap_err().contains("secret"));
        assert!(with_settings::<()>(root, || panic!("invalid settings ran action")).is_err());
    }
}

#[test]
fn refresh_invalidates_requests_queued_before_offline_switch() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    save(root, settings("direct", false)).unwrap();
    with_settings(root, || {
        assert!(!offline());
        save(root, settings("direct", true))?;
        assert!(!offline());
        refresh()?;
        assert!(offline());
        assert!(metadata_agent().get("https://127.0.0.1:1").call().is_err());
        Ok(())
    })
    .unwrap();
}

#[test]
fn stale_agents_stop_before_io_and_new_clients_use_the_new_proxy() {
    use std::net::TcpListener;

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let old = TcpListener::bind("127.0.0.1:0").unwrap();
    let new = TcpListener::bind("127.0.0.1:0").unwrap();
    old.set_nonblocking(true).unwrap();
    let old_proxy = format!("http://{}", old.local_addr().unwrap());
    let new_proxy = format!("http://{}", new.local_addr().unwrap());
    save(root, settings(&old_proxy, false)).unwrap();
    with_settings(root, || {
        let stale = metadata_agent();
        save(root, settings(&new_proxy, false))?;
        let error = stale.get("https://example.com/").call().unwrap_err();
        assert!(matches!(error, ureq::Error::Io(e) if e.kind() == ErrorKind::PermissionDenied));
        assert!(old.accept().is_err());

        let accepted = thread::spawn(move || new.accept().unwrap().1);
        assert!(metadata_get("https://example.com/").is_err());
        assert_eq!(accepted.join().unwrap().ip().to_string(), "127.0.0.1");
        assert!(old.accept().is_err());
        Ok(())
    })
    .unwrap();
}

#[test]
fn stale_agents_stop_before_io_after_offline_switch() {
    use std::net::TcpListener;

    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let proxy = TcpListener::bind("127.0.0.1:0").unwrap();
    proxy.set_nonblocking(true).unwrap();
    save(
        root,
        settings(&format!("http://{}", proxy.local_addr().unwrap()), false),
    )
    .unwrap();
    with_settings(root, || {
        let stale = metadata_agent();
        save(root, settings("direct", true))?;
        assert!(stale.get("https://example.com/").call().is_err());
        assert!(proxy.accept().is_err());
        Ok(())
    })
    .unwrap();
}

#[test]
fn captured_context_restores_root_routing_and_offline_on_another_thread() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("preview");
    save(&root, settings("direct", true)).unwrap();
    assert_eq!(data_root(), None);
    with_settings(&root, || {
        let context = capture();
        let expected = root.clone();
        thread::spawn(move || {
            assert_eq!(data_root(), None);
            context.run(|| {
                assert_eq!(data_root().as_deref(), Some(expected.as_path()));
                assert!(offline());
                assert!(metadata_agent().config().proxy().is_none());
            });
            assert_eq!(data_root(), None);
            assert!(!offline());
        })
        .join()
        .unwrap();
        Ok(())
    })
    .unwrap();
    assert_eq!(data_root(), None);
}

#[test]
fn offline_policy_and_launch_restrictions_are_independent_and_unwind_safe() {
    let tmp = tempfile::tempdir().unwrap();
    let online = tmp.path().join("online");
    let offline = tmp.path().join("offline");
    save(&offline, settings("direct", true)).unwrap();
    download::cache_only(true, || {
        with_settings(&online, || {
            assert!(download::offline());
            Ok(())
        })
        .unwrap();
    });
    with_settings(&offline, || {
        download::cache_only(false, || assert!(download::offline()));
        assert!(!thread::spawn(download::offline).join().unwrap());
        Ok(())
    })
    .unwrap();
    let result = std::panic::catch_unwind(|| {
        with_settings::<()>(&offline, || panic!("interrupted request"))
    });
    assert!(result.is_err());
    assert!(!download::offline());
}

#[test]
fn one_installation_cannot_grant_permission_to_another_request() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let saved = settings("direct", true);
    save(root, saved.clone()).unwrap();
    let snapshot = Snapshot {
        root: root.into(),
        route: saved.proxy.clone(),
        offline: false,
        repair: true,
    };
    with_settings(root, || {
        assert!(request_allowed().is_err());
        with_installation_policy(root, true, || {
            request_allowed().unwrap();
            validate_snapshot(&snapshot).unwrap();
            with_settings(root, || {
                assert!(request_allowed().is_err());
                assert!(validate_snapshot(&snapshot).is_err());
                Ok(())
            })?;
            assert_eq!(load(root)?, saved);
            Ok(())
        })?;
        assert!(request_allowed().is_err());
        assert!(validate_snapshot(&snapshot).is_err());
        assert_eq!(load(root)?, saved);
        Ok(())
    })
    .unwrap();
}

#[test]
fn offline_uses_verified_cache_even_on_refresh_and_blocks_provider_requests() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    let cache = root.join("runtime");
    fs::create_dir_all(cache.join("versions")).unwrap();
    let sha1 = "a9993e364706816aba3e25717850c26c9cd0d89d";
    let url = format!("https://piston-meta.mojang.com/v1/packages/{sha1}/26.3.json");
    let catalog = serde_json::json!({"versions": [{
        "id": "26.3", "type": "release", "url": url, "sha1": sha1
    }]});
    fs::write(
        cache.join("versions/version_manifest_v2.json"),
        catalog.to_string(),
    )
    .unwrap();
    let file = download::Artifact {
        path: "object".into(),
        url,
        size: 3,
        sha1: sha1.into(),
    };
    save(root, settings("http://127.0.0.1:8080", true)).unwrap();
    with_settings(root, || {
        let rows = manifest::catalog(&cache, true)?;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].id, "26.3");
        let cancel = AtomicBool::new(false);
        let files = std::slice::from_ref(&file);
        let progress = |_, _, bytes, pending| assert_eq!((bytes, pending), (0, 0));
        let java = || download::fetch(&cache, files, &cancel, &progress);
        let game = || download::fetch_game(&cache, files, &cancel, &progress, true);
        let path = cache.join(&file.path);
        assert!(java().unwrap_err().contains("offline"));
        fs::write(&path, b"abc").unwrap();
        java()?;
        game()?;
        fs::write(&path, b"bad").unwrap();
        assert!(game().unwrap_err().contains("offline"));
        assert_eq!(fs::read(path).unwrap(), b"bad");
        let url = "https://127.0.0.1:1/";
        assert!(loader_catalog::fetch(url).unwrap_err().contains("offline"));
        let agent = pack::agent();
        for result in [agent.get(url).call(), agent.post(url).send_json(())] {
            assert!(matches!(result, Err(ureq::Error::Io(e)) if e.to_string().contains("offline")));
        }
        assert!(modrinth::search("test", "26.3", mods::Target::Fabric).is_err());
        Ok(())
    })
    .unwrap();
}

#[test]
fn bounded_json_retries_a_stalled_body_but_not_invalid_json_or_http_denial() {
    struct Stalled;
    impl io::Read for Stalled {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::TimedOut.into())
        }
    }
    let mut calls = 0;
    let value: u32 = catalog_response("test", "invalid", 64, || {
        calls += 1;
        Ok(if calls == 1 {
            Body::builder().reader(Stalled)
        } else {
            Body::builder().data(b"21")
        })
    })
    .unwrap();
    assert_eq!((value, calls), (21, 2));
    calls = 0;
    assert_eq!(
        catalog_response::<u32>("test", "invalid", 64, || {
            calls += 1;
            Ok(Body::builder().data(b"broken"))
        })
        .unwrap_err(),
        "invalid"
    );
    assert_eq!(calls, 1);
    calls = 0;
    assert!(matches!(
        catalog_get(|| {
            calls += 1;
            Err(ureq::Error::StatusCode(403))
        }),
        Err(ureq::Error::StatusCode(403))
    ));
    assert_eq!(calls, 1);
}

#[test]
fn fresh_clients_share_one_connection_across_threads_only_for_the_same_root() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    let tmp = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        for expected in [2, 1] {
            let (mut conn, _) = listener.accept().unwrap();
            conn.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
            for _ in 0..expected {
                let mut lines = BufReader::new(&conn).lines();
                assert_eq!(lines.next().unwrap().unwrap(), "GET / HTTP/1.1");
                let headers = lines
                    .map(Result::unwrap)
                    .take_while(|line| !line.is_empty())
                    .collect::<Vec<_>>()
                    .join("\n");
                assert!(headers.contains("gzip"));
                conn.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n42")
                    .unwrap();
            }
        }
    });
    for name in ["preview", "preview", "release"] {
        let root = tmp.path().join(name);
        save(&root, settings("direct", false)).unwrap();
        std::thread::scope(|scope| {
            scope
                .spawn(|| {
                    with_settings(&root, || {
                        let n = pack::agent()
                            .get(&url)
                            .config()
                            .https_only(false)
                            .timeout_global(Some(Duration::from_secs(3)))
                            .build()
                            .call()
                            .unwrap()
                            .body_mut()
                            .read_to_string()
                            .unwrap();
                        assert_eq!(n, "42");
                        Ok(())
                    })
                })
                .join()
                .unwrap()
                .unwrap()
        });
    }
    server.join().unwrap();
}

#[test]
fn counts_only_regular_runtime_files_without_following_links() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path();
    assert_eq!(cache_size(root).unwrap(), 0);
    save(root, settings("direct", true)).unwrap();
    fs::create_dir(root.join("games")).unwrap();
    fs::write(root.join("games/world"), b"not cache").unwrap();
    let cache = root.join("runtime");
    fs::create_dir_all(cache.join("jvm/major/bin")).unwrap();
    fs::write(cache.join("jvm/major/bin/java"), b"java").unwrap();
    fs::write(cache.join("object"), b"abc").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::symlink;
        symlink(root.join("games"), cache.join("outside")).unwrap();
        symlink(cache.join("object"), cache.join("alias")).unwrap();
        let linked = root.join("linked-root");
        symlink(root, &linked).unwrap();
        assert!(cache_size(&linked).is_err());
        assert!(load(&linked).is_err());
        assert!(save(&linked, Settings::default()).is_err());
    }
    assert_eq!(cache_size(root).unwrap(), 7);
    assert_eq!(fs::read(cache.join("object")).unwrap(), b"abc");
}
