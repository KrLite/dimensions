use super::*;
use crate::{download, loader_catalog, manifest, modrinth, mods, pack};
use std::{sync::atomic::AtomicBool, thread};
use ureq::ProxyProtocol;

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
