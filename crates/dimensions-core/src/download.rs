use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf, is_separator},
    sync::{
        LazyLock, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

use sha1::{Digest, Sha1};
use tempfile::NamedTempFile;
use ureq::{Agent, Body, Error, http::Response};

const WORKERS: usize = 8;

type Request<'a> = dyn Fn(&str) -> Result<Response<Body>, Error> + Sync + 'a;
type Check<'a> = dyn Fn() -> io::Result<()> + 'a;

#[derive(Clone, Debug)]
pub struct Artifact {
    pub path: PathBuf,
    pub url: String,
    pub size: u64,
    pub sha1: String,
}

pub fn fetch(
    root: &Path,
    files: &[Artifact],
    cancel: &AtomicBool,
    progress: &(dyn Fn(usize, usize) + Sync),
) -> Result<(), String> {
    let agent = LazyLock::new(|| {
        let timeout = Some(Duration::from_secs(10));
        Agent::new_with_config(
            Agent::config_builder()
                .https_only(true)
                .max_redirects(0)
                .timeout_resolve(timeout)
                .timeout_connect(timeout)
                .timeout_per_read(timeout)
                .timeout_per_write(timeout)
                .timeout_global(Some(Duration::from_secs(300)))
                .build(),
        )
    });
    fetch_with(root, files, cancel, progress, &|url| {
        agent.get(url).header("Accept-Encoding", "identity").call()
    })
}

struct Job<'a> {
    file: &'a Artifact,
    sha1: [u8; 20],
    copies: usize,
}

fn fetch_with(
    root: &Path,
    files: &[Artifact],
    cancel: &AtomicBool,
    progress: &(dyn Fn(usize, usize) + Sync),
    request: &Request<'_>,
) -> Result<(), String> {
    let failure = OnceLock::new();
    let check = || {
        if cancel.load(Ordering::Relaxed) || failure.get().is_some() {
            Err(io::Error::other("Download cancelled"))
        } else {
            Ok(())
        }
    };

    // One writer per destination, even when multiple entries share an object.
    let mut jobs = HashMap::with_capacity(files.len());
    for file in files {
        check().map_err(|e| e.to_string())?;
        let sha1 = validate(file)?;
        let job = jobs.entry(&file.path).or_insert(Job {
            file,
            sha1,
            copies: 0,
        });
        if job.sha1 != sha1 || job.file.size != file.size {
            return Err(format!("Conflicting downloads for {}", file.path.display()));
        }
        job.copies += 1;
    }

    let workers = WORKERS.min(jobs.len());
    let pending = Mutex::new(jobs.into_values());
    let verified = Mutex::new(0);
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| {
                let mut buffer = [0; 64 * 1024];
                let mut path = PathBuf::new();
                while check().is_ok() {
                    let Some(job) = pending.lock().unwrap().next() else {
                        break;
                    };
                    if let Err(e) = job.run(root, &mut path, &mut buffer, request, &check) {
                        failure.get_or_init(|| format!("{}: {e}", job.file.path.display()));
                        break;
                    }
                    // Serializing the callback as well as the count prevents reordered reports.
                    let mut done = verified.lock().unwrap();
                    if check().is_err() {
                        break;
                    }
                    *done += job.copies;
                    progress(*done, files.len());
                }
            });
        }
    });
    if let Some(error) = failure.into_inner() {
        return Err(error);
    }
    if cancel.load(Ordering::Relaxed) {
        return Err("Download cancelled".into());
    }
    Ok(())
}

fn validate(file: &Artifact) -> Result<[u8; 20], String> {
    let path = &file.path;
    if !path.to_str().is_some_and(|s| {
        s.split(is_separator).all(|part| {
            !part.is_empty() && !part.ends_with(['.', ' ']) && !part.contains([':', '\\', '\0'])
        })
    }) {
        return Err(format!("Invalid cache path: {}", path.display()));
    }
    let authority = file
        .url
        .strip_prefix("https://")
        .and_then(|url| url.split_once('/'))
        .map(|(host, _)| host);
    if !matches!(
        authority,
        Some(
            "piston-meta.mojang.com"
                | "piston-data.mojang.com"
                | "libraries.minecraft.net"
                | "resources.download.minecraft.net"
        )
    ) {
        return Err(format!("Untrusted download URL for {}", path.display()));
    }
    let hash = &file.sha1;
    if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("Invalid SHA-1 for {}", path.display()));
    }
    Ok(std::array::from_fn(|i| {
        u8::from_str_radix(&hash[i * 2..i * 2 + 2], 16).unwrap()
    }))
}

fn metadata(path: &Path) -> io::Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    let linked = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    if linked {
        return Err(io::Error::other("Link in download cache"));
    }
    Ok(meta)
}

impl Job<'_> {
    // Walk from the cache outwards: never create a child under an unchecked parent.
    fn destination(&self, root: &Path, path: &mut PathBuf) -> io::Result<Option<u64>> {
        path.clear();
        path.push(root.components().as_path());
        for part in &self.file.path {
            let parent = match metadata(path) {
                Err(e) if e.kind() == ErrorKind::NotFound => {
                    fs::create_dir_all(&*path)?;
                    metadata(path)?
                }
                result => result?,
            };
            if !parent.is_dir() {
                return Err(io::Error::other("Not a cache directory"));
            }
            path.push(part);
        }
        match metadata(path) {
            Ok(meta) if meta.is_file() => Ok(Some(meta.len())),
            Ok(_) => Err(io::Error::other("Not a regular cache file")),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e),
        }
    }

    fn verify(
        &self,
        mut input: impl Read,
        mut output: impl Write,
        buffer: &mut [u8],
        check: &Check<'_>,
    ) -> io::Result<bool> {
        let mut digest = Sha1::new();
        let mut remaining = self.file.size;
        loop {
            check()?;
            let n = input.read(buffer)?;
            if n == 0 {
                return Ok(remaining == 0 && digest.finalize()[..] == self.sha1);
            }
            if n as u64 > remaining {
                return Ok(false);
            }
            remaining -= n as u64;
            digest.update(&buffer[..n]);
            output.write_all(&buffer[..n])?;
        }
    }

    fn run(
        &self,
        root: &Path,
        path: &mut PathBuf,
        buffer: &mut [u8],
        request: &Request<'_>,
        check: &Check<'_>,
    ) -> io::Result<()> {
        if self.destination(root, path)? == Some(self.file.size)
            && self.verify(File::open(&*path)?, io::sink(), buffer, check)?
        {
            return Ok(());
        }
        retry(check, || {
            let response = request(&self.file.url)?;
            let status = response.status().as_u16();
            if status != 200 {
                return Err(Error::StatusCode(status));
            }
            check()?;
            self.destination(root, path)?;
            let mut temp = NamedTempFile::new_in(path.parent().unwrap())?;
            let body = response.into_body().into_reader();
            if !self.verify(body, &mut temp, buffer, check)? {
                return Err(
                    io::Error::new(ErrorKind::InvalidData, "Size or SHA-1 mismatch").into(),
                );
            }
            self.destination(root, path)?;
            check()?;
            temp.persist(&*path).map_err(|e| e.error)?;
            Ok(())
        })
    }
}

fn transient(error: &Error) -> bool {
    match error {
        Error::StatusCode(408 | 425 | 429 | 500 | 502..=504)
        | Error::Timeout(_)
        | Error::HostNotFound
        | Error::ConnectionFailed => true,
        Error::Io(e) => matches!(
            e.kind(),
            ErrorKind::TimedOut
                | ErrorKind::WouldBlock
                | ErrorKind::Interrupted
                | ErrorKind::UnexpectedEof
                | ErrorKind::BrokenPipe
                | ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::ConnectionRefused
                | ErrorKind::NotConnected
                | ErrorKind::NetworkUnreachable
                | ErrorKind::HostUnreachable
        ),
        _ => false,
    }
}

fn retry(check: &Check<'_>, mut attempt: impl FnMut() -> Result<(), Error>) -> io::Result<()> {
    let mut delays = [8, 16].into_iter();
    loop {
        check()?;
        let Err(error) = attempt() else {
            return Ok(());
        };
        let Some(ticks) = delays.next().filter(|_| transient(&error)) else {
            return Err(error.into_io());
        };
        for _ in 0..ticks {
            check()?;
            thread::sleep(Duration::from_millis(25));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    fn artifact(path: &str) -> Artifact {
        Artifact {
            path: path.into(),
            url: "https://resources.download.minecraft.net/a9/object".into(),
            size: 3,
            sha1: "a9993e364706816aba3e25717850c26c9cd0d89d".into(),
        }
    }

    fn offline(root: &Path, files: &[Artifact], request: &Request<'_>) -> Result<(), String> {
        fetch_with(root, files, &AtomicBool::new(false), &|_, _| {}, request)
    }

    #[test]
    fn rejects_unsafe_inputs_before_any_writes_or_requests() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("cache");
        let reject = |bad| {
            assert!(offline(&root, &[artifact("good"), bad], &|_| unreachable!()).is_err());
        };
        for path in [
            "", "/abs", "../out", "a/../b", "a/./b", "..\\out", "C:\\out",
        ] {
            reject(artifact(path));
        }
        for url in [
            "http://libraries.minecraft.net/file",
            "https://libraries.minecraft.net.evil.test/file",
            "https://piston-data.mojang.com@evil.test/file",
            "https://evil.test/piston-meta.mojang.com/file",
            "https://resources.download.minecraft.net:8443/file",
        ] {
            let mut bad = artifact("other");
            bad.url = url.into();
            reject(bad);
        }
        let mut bad = artifact("other");
        bad.sha1 = "g".repeat(40);
        reject(bad);
        let mut conflict = artifact("good");
        conflict.size += 1;
        reject(conflict);
        assert!(!root.exists());
    }

    #[cfg(unix)]
    #[test]
    fn never_traverses_links_or_reuses_linked_files() {
        use std::os::unix::fs::symlink;

        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let outside = tempfile::tempdir().unwrap();
        let target = outside.path().join("file");
        fs::write(&target, b"abc").unwrap();
        symlink(outside.path(), root.join("link")).unwrap();
        symlink(&target, root.join("file")).unwrap();
        symlink(root.join("missing"), root.join("dangling")).unwrap();
        for path in ["link/new/file", "file", "dangling"] {
            assert!(offline(root, &[artifact(path)], &|_| unreachable!()).is_err());
        }
        assert!(offline(&root.join("link"), &[artifact("file")], &|_| unreachable!()).is_err());
        assert!(!outside.path().join("new").exists());
        assert_eq!(fs::read(target).unwrap(), b"abc");
    }

    #[test]
    fn rejects_redirects_and_invalid_bodies_without_replacing_cache() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        fs::write(&path, b"old").unwrap();
        for (status, data) in [(302u16, "abc"), (200, "ab"), (200, "abcd"), (200, "bad")] {
            let called = AtomicBool::new(false);
            let result = fetch_with(
                dir.path(),
                &[artifact("file")],
                &AtomicBool::new(false),
                &|_, _| unreachable!(),
                &|_| {
                    assert!(!called.swap(true, Ordering::Relaxed));
                    Ok(Response::builder()
                        .status(status)
                        .body(Body::builder().data(data))?)
                },
            );
            assert!(result.is_err());
            assert!(called.load(Ordering::Relaxed));
            assert_eq!(fs::read(&path).unwrap(), b"old");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
        }
    }

    #[test]
    fn retries_transient_failure_then_reuses_verified_replacement() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        fs::write(&path, b"old").unwrap();
        let calls = AtomicUsize::new(0);
        let files = [artifact("file"), artifact("file")];
        offline(dir.path(), &files, &|_| {
            if calls.fetch_add(1, Ordering::Relaxed) == 0 {
                return Err(Error::StatusCode(503));
            }
            Ok(Response::new(Body::builder().data("abc")))
        })
        .unwrap();
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        assert_eq!(fs::read(path).unwrap(), b"abc");
        offline(dir.path(), &files, &|_| unreachable!()).unwrap();
    }

    #[test]
    fn counts_verified_hits_and_downloads_in_order_across_workers() {
        let dir = tempfile::tempdir().unwrap();
        let files: Vec<_> = (0..WORKERS * 3)
            .map(|i| artifact(&format!("objects/{i}")))
            .collect();
        let reports = Mutex::new(Vec::new());
        let cancel = AtomicBool::new(false);
        for cached in [false, true] {
            fetch_with(
                dir.path(),
                &files,
                &cancel,
                &|done, total| reports.lock().unwrap().push((done, total)),
                &|_| {
                    assert!(!cached);
                    Ok(Response::new(Body::builder().data("abc")))
                },
            )
            .unwrap();
            let expected: Vec<_> = (1..=files.len()).map(|n| (n, files.len())).collect();
            assert_eq!(*reports.lock().unwrap(), expected);
            reports.lock().unwrap().clear();
        }
    }

    #[test]
    fn cancellation_prevents_requests_and_publication() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(true);
        let files = [artifact("file")];
        let run = |request: &Request<'_>| {
            fetch_with(dir.path(), &files, &cancel, &|_, _| unreachable!(), request)
        };
        assert!(run(&|_| unreachable!()).is_err());
        cancel.store(false, Ordering::Relaxed);
        assert!(
            run(&|_| {
                cancel.store(true, Ordering::Relaxed);
                Ok(Response::new(Body::builder().data("abc")))
            })
            .is_err()
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
