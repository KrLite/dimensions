use std::{
    cell::Cell,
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
use url::Url;

const WORKERS: usize = 8;
const MAX_REDIRECTS: usize = 5;

thread_local! {
    static CACHE_ONLY: Cell<bool> = const { Cell::new(false) };
}

pub(crate) fn offline() -> bool {
    // Launch::Offline and the root's download policy can each forbid network access.
    CACHE_ONLY.get() || crate::network::offline()
}

pub(crate) fn missing(message: impl Into<String>) -> String {
    crate::operation::fail("missing_files", message)
}

pub(crate) fn cache_only<T>(offline: bool, f: impl FnOnce() -> T) -> T {
    struct Restore(bool);

    impl Drop for Restore {
        fn drop(&mut self) {
            CACHE_ONLY.set(self.0);
        }
    }

    let _restore = Restore(CACHE_ONLY.replace(offline));
    f()
}

pub(crate) type Request<'a> = dyn Fn(&str) -> Result<Response<Body>, Error> + Sync + 'a;
type Check<'a> = dyn Fn() -> io::Result<()> + 'a;

// Verified entries, total entries, verified network bytes, bytes still needed.
pub type Progress<'a> = dyn Fn(usize, usize, u64, u64) + Sync + 'a;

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
    progress: &Progress<'_>,
) -> Result<(), String> {
    download(root, files, cancel, progress, Policy::Java)
}

pub fn fetch_game(
    root: &Path,
    files: &[Artifact],
    cancel: &AtomicBool,
    progress: &Progress<'_>,
    mirror: bool,
) -> Result<(), String> {
    download(root, files, cancel, progress, Policy::Game { mirror })
}

#[derive(Clone, Copy)]
enum Policy {
    Java,
    Game { mirror: bool },
}

fn download(
    root: &Path,
    files: &[Artifact],
    cancel: &AtomicBool,
    progress: &Progress<'_>,
    policy: Policy,
) -> Result<(), String> {
    // The first caller of the lazy agent is a worker, not the settings thread.
    let builder = crate::network::builder();
    let agent = LazyLock::new(|| {
        let timeout = Some(Duration::from_secs(10));
        Agent::new_with_config(
            builder
                .timeout_resolve(timeout)
                .timeout_connect(timeout)
                // Limit stalls, not the total duration of a progressing download.
                .timeout_per_read(Some(Duration::from_secs(30)))
                .timeout_per_write(timeout)
                .build(),
        )
    });
    fetch_with(root, files, cancel, progress, policy, &|url| {
        agent.get(url).header("Accept-Encoding", "identity").call()
    })
}

struct Job<'a> {
    file: &'a Artifact,
    sha1: [u8; 20],
    copies: usize,
    mirror: Option<Mirror<'a>>,
}

struct Mirror<'a> {
    prefix: &'static str,
    path: &'a str,
}

impl Mirror<'_> {
    fn get(&self, request: &Request<'_>, check: &Check<'_>) -> Result<Response<Body>, Error> {
        let mut url = format!(
            "https://bmclapi2.bangbang93.com{}/{}",
            self.prefix, self.path
        );
        let mut remaining = MAX_REDIRECTS;
        loop {
            check()?;
            let response = request(&url)?;
            let status = response.status().as_u16();
            if !matches!(status, 301 | 302 | 303 | 307 | 308) || remaining == 0 {
                return Ok(response);
            }
            remaining -= 1;
            url = response
                .headers()
                .get("location")
                .and_then(|value| value.to_str().ok())
                .and_then(|location| mirror_redirect(&url, location))
                .ok_or(Error::StatusCode(status))?;
        }
    }
}

// Version JSON has a trusted digest but no size in the v2 catalog. Use the
// same redirect policy as sized artifacts, never the unpinned catalog itself.
pub(crate) fn mirror_package(
    url: &str,
    request: &Request<'_>,
) -> Result<Option<Response<Body>>, String> {
    mirror_package_with(url, request, &crate::operation::checkpoint)
}

pub(crate) fn mirror_package_with(
    url: &str,
    request: &Request<'_>,
    check: &dyn Fn() -> Result<(), String>,
) -> Result<Option<Response<Body>>, String> {
    let Some(path) = url.strip_prefix("https://piston-meta.mojang.com/") else {
        return Ok(None);
    };
    if !path.starts_with("v1/packages/") {
        return Ok(None);
    }
    let mut url = format!("https://bmclapi2.bangbang93.com/{path}");
    let mut remaining = MAX_REDIRECTS;
    loop {
        check()?;
        let response = match request(&url) {
            Ok(response) => response,
            Err(_) => return Ok(None),
        };
        let status = response.status().as_u16();
        if !matches!(status, 301 | 302 | 303 | 307 | 308) || remaining == 0 {
            return Ok(Some(response));
        }
        remaining -= 1;
        let Some(next) = response
            .headers()
            .get("location")
            .and_then(|value| value.to_str().ok())
            .and_then(|location| mirror_redirect(&url, location))
        else {
            return Ok(None);
        };
        url = next;
    }
}

fn mirror_redirect(from: &str, location: &str) -> Option<String> {
    // URL parsing normalizes away an empty userinfo section.
    if location.split('?').next()?.contains('@') || location.contains('\\') {
        return None;
    }
    let url = Url::parse(from).ok()?.join(location).ok()?;
    let host = url.domain()?;
    (url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && url.password().is_none()
        && url.fragment().is_none()
        && [".bangbang93.com", ".mcsw.io", ".sakura.sld.tw"]
            .into_iter()
            .any(|suffix| host.ends_with(suffix)))
    .then(|| url.into())
}

fn fetch_with(
    root: &Path,
    files: &[Artifact],
    cancel: &AtomicBool,
    progress: &Progress<'_>,
    policy: Policy,
    request: &Request<'_>,
) -> Result<(), String> {
    // Revalidate persisted policy once per outbound request. Reads already in
    // progress finish under their original route; redirects, retries and later
    // files cannot start under a stale or newly offline policy.
    let request = |url: &str| {
        crate::network::request_allowed()?;
        request(url)
    };
    // One writer per destination, even when multiple entries share an object.
    let mut jobs = HashMap::with_capacity(files.len());
    for file in files {
        if cancel.load(Ordering::Relaxed) {
            return Err("Download cancelled".into());
        }
        let (sha1, mirror) = validate(file, policy)?;
        let job = jobs.entry(&file.path).or_insert(Job {
            file,
            sha1,
            copies: 0,
            mirror,
        });
        if job.sha1 != sha1 || job.file.size != file.size {
            return Err(format!("Conflicting downloads for {}", file.path.display()));
        }
        job.copies += 1;
    }

    // Finish checking the whole cache before announcing the network budget.
    let misses = Mutex::new((Vec::new(), files.len(), 0u64));
    run_jobs(jobs.into_values(), cancel, |job, path, buffer, check| {
        if job.destination(root, path)? == Some(job.file.size)
            && job.verify(File::open(&*path)?, io::sink(), buffer, check)?
        {
            return Ok(());
        }
        let (pending, cached, needed) = &mut *misses.lock().unwrap();
        *needed = needed
            .checked_add(job.file.size)
            .ok_or_else(|| io::Error::other("Download size overflow"))?;
        *cached -= job.copies;
        pending.push(job);
        Ok(())
    })?;
    let (pending, cached, needed) = misses.into_inner().unwrap();
    // All jobs borrow the same input slice, so address order is caller order.
    if offline()
        && let Some(first) = pending
            .iter()
            .min_by_key(|job| std::ptr::from_ref(job.file))
    {
        return Err(missing(format!(
            "{} is missing or corrupt. Go online and verify the installation before playing offline.",
            first.file.path.display()
        )));
    }
    progress(cached, files.len(), 0, needed);

    let verified = Mutex::new((cached, 0u64));
    run_jobs(pending.into_iter(), cancel, |job, path, buffer, check| {
        job.download(root, path, buffer, &request, check)?;
        // Only a persisted, SHA-verified body earns bytes, never a partial read or retry.
        // Serialize the callback with the counters to keep reports in order.
        let (done, bytes) = &mut *verified.lock().unwrap();
        check()?;
        *done += job.copies;
        *bytes += job.file.size;
        progress(*done, files.len(), *bytes, needed - *bytes);
        Ok(())
    })
}

fn run_jobs<'a>(
    jobs: impl ExactSizeIterator<Item = Job<'a>> + Send,
    cancel: &AtomicBool,
    run: impl Fn(Job<'a>, &mut PathBuf, &mut [u8], &Check<'_>) -> io::Result<()> + Sync,
) -> Result<(), String> {
    let failure = OnceLock::new();
    let network = crate::network::capture();
    let operation = crate::operation::capture();
    let check = || {
        if cancel.load(Ordering::Relaxed) || failure.get().is_some() {
            Err(io::Error::other("Download cancelled"))
        } else {
            Ok(())
        }
    };
    let workers = WORKERS.min(jobs.len());
    let pending = Mutex::new(jobs);
    thread::scope(|scope| {
        for _ in 0..workers {
            let network = network.clone();
            let operation = operation.clone();
            let pending = &pending;
            let run = &run;
            let failure = &failure;
            let check = &check;
            scope.spawn(move || {
                network.run(|| {
                    operation.run(|| {
                        let mut buffer = [0; 64 * 1024];
                        let mut path = PathBuf::new();
                        while check().is_ok() {
                            let Some(job) = pending.lock().unwrap().next() else {
                                break;
                            };
                            let file = job.file;
                            if let Err(e) = run(job, &mut path, &mut buffer, &check) {
                                failure.get_or_init(|| format!("{}: {e}", file.path.display()));
                                break;
                            }
                        }
                    });
                });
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

fn validate(file: &Artifact, policy: Policy) -> Result<([u8; 20], Option<Mirror<'_>>), String> {
    let path = &file.path;
    if !path.to_str().is_some_and(|s| {
        s.split(is_separator).all(|part| {
            !part.is_empty() && !part.ends_with(['.', ' ']) && !part.contains([':', '\\', '\0'])
        })
    }) {
        return Err(format!("Invalid cache path: {}", path.display()));
    }
    let untrusted = || format!("Untrusted download URL for {}", path.display());
    let (host, remote_path) = file
        .url
        .strip_prefix("https://")
        .and_then(|url| url.split_once('/'))
        .filter(|(_, path)| !path.contains(['?', '#', '\\']) && !path.contains(char::is_control))
        .ok_or_else(untrusted)?;
    let prefix = match host.strip_suffix(":443").unwrap_or(host) {
        "piston-meta.mojang.com" | "piston-data.mojang.com" => Some(""),
        "libraries.minecraft.net" => Some("/maven"),
        "resources.download.minecraft.net" => Some("/assets"),
        "maven.fabricmc.net" | "maven.minecraftforge.net"
            if matches!(policy, Policy::Game { .. }) =>
        {
            None
        }
        "maven.quiltmc.org"
            if matches!(policy, Policy::Game { .. })
                && remote_path.starts_with("repository/release/") =>
        {
            None
        }
        "maven.neoforged.net"
            if matches!(policy, Policy::Game { .. }) && remote_path.starts_with("releases/") =>
        {
            None
        }
        _ => return Err(untrusted()),
    };
    // Loader resolvers emit plain Maven paths. Reject escapes from the release repository.
    if prefix.is_none()
        && remote_path.split('/').any(|part| {
            part.is_empty()
                || part.ends_with('.')
                || !part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
        })
    {
        return Err(untrusted());
    }
    let mirror = prefix
        .filter(|_| matches!(policy, Policy::Game { mirror: true }))
        .map(|prefix| Mirror {
            prefix,
            path: remote_path,
        });
    let hash = &file.sha1;
    if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("Invalid SHA-1 for {}", path.display()));
    }
    let sha1 = std::array::from_fn(|i| u8::from_str_radix(&hash[i * 2..i * 2 + 2], 16).unwrap());
    Ok((sha1, mirror))
}

fn metadata(path: &Path) -> io::Result<fs::Metadata> {
    let meta = fs::symlink_metadata(path)?;
    #[cfg(windows)]
    let linked = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    #[cfg(unix)]
    let linked = linked || (meta.is_file() && std::os::unix::fs::MetadataExt::nlink(&meta) != 1);
    if linked {
        return Err(io::Error::other("Link in download cache"));
    }
    Ok(meta)
}

// Only source failures can be fixed by changing servers or retrying.
enum TransferError {
    Local(io::Error),
    Source(Error),
}

impl From<io::Error> for TransferError {
    fn from(error: io::Error) -> Self {
        Self::Local(error)
    }
}

impl From<TransferError> for io::Error {
    fn from(error: TransferError) -> Self {
        match error {
            TransferError::Local(error) => error,
            TransferError::Source(error) => error.into_io(),
        }
    }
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
    ) -> Result<bool, TransferError> {
        let mut digest = Sha1::new();
        let mut remaining = self.file.size;
        loop {
            check()?;
            let n = input
                .read(buffer)
                .map_err(|e| TransferError::Source(Error::Io(e)))?;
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

    fn download(
        &self,
        root: &Path,
        path: &mut PathBuf,
        buffer: &mut [u8],
        request: &Request<'_>,
        check: &Check<'_>,
    ) -> io::Result<()> {
        let mut save = |response: Response<Body>| {
            let status = response.status().as_u16();
            if status != 200 {
                return Err(TransferError::Source(Error::StatusCode(status)));
            }
            check()?;
            self.destination(root, path)?;
            let mut temp = NamedTempFile::new_in(path.parent().unwrap())?;
            let body = response.into_body().into_reader();
            if !self.verify(body, &mut temp, buffer, check)? {
                return Err(TransferError::Source(Error::Io(io::Error::new(
                    ErrorKind::InvalidData,
                    "Size or SHA-1 mismatch",
                ))));
            }
            self.destination(root, path)?;
            check()?;
            temp.persist(&*path).map_err(|e| e.error)?;
            Ok(())
        };
        if let Some(mirror) = &self.mirror
            && let Ok(response) = mirror.get(request, check)
        {
            match save(response) {
                Err(TransferError::Source(_)) => (),
                result => return result.map_err(Into::into),
            }
        }
        retry(check, || {
            save(request(&self.file.url).map_err(TransferError::Source)?)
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

fn retry(
    check: &Check<'_>,
    mut attempt: impl FnMut() -> Result<(), TransferError>,
) -> io::Result<()> {
    let mut delays = [8, 16].into_iter();
    loop {
        check()?;
        let error = match attempt() {
            Ok(()) => return Ok(()),
            Err(TransferError::Local(error)) => return Err(error),
            Err(TransferError::Source(error)) => error,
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

    fn fetch_java(root: &Path, files: &[Artifact], request: &Request<'_>) -> Result<(), String> {
        fetch_with(
            root,
            files,
            &AtomicBool::new(false),
            &|_, _, _, _| {},
            Policy::Java,
            request,
        )
    }

    const MIRRORED: Policy = Policy::Game { mirror: true };
    const ASSET: &str = "https://bmclapi2.bangbang93.com/assets/a9/object";

    #[test]
    fn cache_only_requires_verified_files_for_java_and_game_without_requests() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        fs::write(root.join("hit"), b"abc").unwrap();
        fs::write(root.join("corrupt"), b"bad").unwrap();
        cache_only(true, || {
            for policy in [Policy::Java, MIRRORED, Policy::Game { mirror: false }] {
                let fetch = |files: &[Artifact]| {
                    fetch_with(
                        root,
                        files,
                        &AtomicBool::new(false),
                        &|_, _, _, _| {},
                        policy,
                        &|url| panic!("unexpected request: {url}"),
                    )
                };
                fetch(&[artifact("hit")]).unwrap();
                for (first, second) in [("missing", "corrupt"), ("corrupt", "missing")] {
                    let error =
                        fetch(&[artifact("hit"), artifact(first), artifact(second)]).unwrap_err();
                    assert!(error.starts_with(first), "{error}");
                    assert!(error.contains("online") && error.contains("verify"));
                }
            }
        });
        assert_eq!(fs::read(root.join("corrupt")).unwrap(), b"bad");
        assert!(!root.join("missing").exists());
    }

    #[test]
    fn consent_only_repairs_missing_or_invalid_files_and_does_not_survive_failure() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let cache = root.join("cache");
        fs::create_dir(&cache).unwrap();
        fs::write(cache.join("good"), b"abc").unwrap();
        fs::write(cache.join("broken"), b"bad").unwrap();
        let files = [artifact("good"), artifact("broken"), artifact("missing")];
        let calls = AtomicUsize::new(0);
        let cancel = AtomicBool::new(false);
        let run = |repair, files: &[Artifact], body: &'static str| {
            crate::network::with_installation_policy(root, repair, || {
                cache_only(!repair, || {
                    fetch_with(
                        &cache,
                        files,
                        &cancel,
                        &|_, _, _, _| {},
                        Policy::Game { mirror: false },
                        &|_| {
                            calls.fetch_add(1, Ordering::Relaxed);
                            Ok(Response::new(Body::builder().data(body)))
                        },
                    )
                })
            })
        };
        assert!(run(false, &files, "abc").is_err());
        assert_eq!(calls.load(Ordering::Relaxed), 0);
        crate::network::save(
            root,
            crate::network::Settings {
                proxy: "direct".into(),
                offline: true,
            },
        )
        .unwrap();
        assert!(run(true, &files[1..2], "bad").is_err());
        assert_eq!(fs::read(cache.join("broken")).unwrap(), b"bad");
        assert!(run(false, &files, "abc").is_err());
        cancel.store(true, Ordering::Release);
        assert!(run(true, &files, "abc").is_err());
        assert_eq!(calls.load(Ordering::Relaxed), 1);
        cancel.store(false, Ordering::Release);
        run(true, &files, "abc").unwrap();
        run(false, &files, "abc").unwrap();
        assert_eq!(calls.into_inner(), 3);
        assert!(crate::network::load(root).unwrap().offline);
    }

    #[test]
    fn cache_only_is_thread_local_and_restores_nested_scopes_on_unwind() {
        let dir = tempfile::tempdir().unwrap();
        let fetch = |name| {
            fetch_java(dir.path(), &[artifact(name)], &|_| {
                Ok(Response::new(Body::builder().data("abc")))
            })
        };
        cache_only(true, || {
            assert!(offline());
            thread::scope(|s| s.spawn(|| fetch("other")).join().unwrap()).unwrap();
            cache_only(false, || {
                assert!(!offline());
                fetch("nested")
            })
            .unwrap();
            assert!(fetch("blocked").is_err());
            assert!(std::panic::catch_unwind(|| cache_only(false, || panic!())).is_err());
            assert!(offline());
            assert!(fetch("still-blocked").is_err());
        });
        assert!(!offline());
        fetch("restored").unwrap();
    }

    #[test]
    fn loader_repositories_are_game_only_and_never_mirrored() {
        let mut file = artifact("library.jar");
        for base in [
            "maven.fabricmc.net",
            "maven.minecraftforge.net",
            "maven.quiltmc.org/repository/release",
            "maven.neoforged.net/releases",
        ] {
            file.url = format!("https://{base}/org/example/1.0+build/library.jar");
            assert!(validate(&file, MIRRORED).unwrap().1.is_none());
            assert!(validate(&file, Policy::Java).is_err());
        }
        for path in [
            "maven.fabricmc.net.example.org/lib.jar",
            "maven.minecraftforge.net.example.org/lib.jar",
            "maven.minecraftforge.net/net/%2e%2e/lib.jar",
            "maven.quiltmc.org/repository/snapshot/lib.jar",
            "maven.quiltmc.org/repository/release/../snapshot/lib.jar",
            "maven.neoforged.net/releases/%2e%2e/other/lib.jar",
            "maven.neoforged.net/releases-other/lib.jar",
            "repo.maven.apache.org/maven2/lib.jar",
        ] {
            file.url = format!("https://{path}");
            assert!(validate(&file, MIRRORED).is_err(), "{path}");
        }
    }

    #[test]
    fn only_game_minecraft_sources_use_the_mirror() {
        for (origin, target) in [
            (
                "libraries.minecraft.net/org/lib%20a.jar",
                "bmclapi2.bangbang93.com/maven/org/lib%20a.jar",
            ),
            (
                "resources.download.minecraft.net/a9/object",
                "bmclapi2.bangbang93.com/assets/a9/object",
            ),
            (
                "piston-meta.mojang.com/v1/version.json",
                "bmclapi2.bangbang93.com/v1/version.json",
            ),
            (
                "piston-data.mojang.com/v1/client.jar",
                "bmclapi2.bangbang93.com/v1/client.jar",
            ),
            (
                "maven.fabricmc.net/net/loader.jar",
                "maven.fabricmc.net/net/loader.jar",
            ),
        ] {
            let mut file = artifact("file");
            file.url = format!("https://{origin}");
            for mirror in [false, true] {
                let dir = tempfile::tempdir().unwrap();
                let expected = format!("https://{}", if mirror { target } else { origin });
                fetch_with(
                    dir.path(),
                    std::slice::from_ref(&file),
                    &AtomicBool::new(false),
                    &|_, _, _, _| {},
                    Policy::Game { mirror },
                    &|url| {
                        assert_eq!(url, expected);
                        Ok(Response::new(Body::builder().data("abc")))
                    },
                )
                .unwrap();
                assert_eq!(fs::read(dir.path().join("file")).unwrap(), b"abc");
            }
        }
    }

    #[test]
    fn follows_only_trusted_mirror_hops_then_falls_back_to_the_original() {
        let dir = tempfile::tempdir().unwrap();
        let file = artifact("file");
        let first = "https://cdn.mcsw.io/download/a?id=1";
        let second = "https://cdn.sakura.sld.tw/b";
        let calls = AtomicUsize::new(0);
        fetch_with(
            dir.path(),
            std::slice::from_ref(&file),
            &AtomicBool::new(false),
            &|_, _, _, _| {},
            MIRRORED,
            &|url| {
                let i = calls.fetch_add(1, Ordering::Relaxed);
                assert_eq!(url, [ASSET, first, second, &file.url][i]);
                if i == 3 {
                    return Ok(Response::new(Body::builder().data("abc")));
                }
                Ok(Response::builder()
                    .status(302)
                    .header("location", [first, second, "https://evil.test/"][i])
                    .body(Body::builder().data("abc"))?)
            },
        )
        .unwrap();
        assert_eq!(calls.into_inner(), 4);
    }

    #[test]
    fn fabric_cannot_redirect_to_a_mirror() {
        let dir = tempfile::tempdir().unwrap();
        let mut file = artifact("loader.jar");
        file.url = "https://maven.fabricmc.net/net/loader.jar".into();
        let result = fetch_with(
            dir.path(),
            std::slice::from_ref(&file),
            &AtomicBool::new(false),
            &|n, t, bytes, left| assert_eq!((n, t, bytes, left), (0, 1, 0, 3)),
            MIRRORED,
            &|url| {
                assert_eq!(url, file.url);
                Ok(Response::builder()
                    .status(302)
                    .header("location", ASSET)
                    .body(Body::builder().data("abc"))?)
            },
        );
        assert!(result.is_err());
        assert!(!dir.path().join(&file.path).exists());
    }

    #[test]
    fn redirect_policy_checks_the_resolved_authority() {
        assert_eq!(
            mirror_redirect(ASSET, "../other").as_deref(),
            Some("https://bmclapi2.bangbang93.com/assets/other")
        );
        for location in [
            "http://cdn.mcsw.io/a",
            "//cdn.mcsw.io.evil.test/a",
            "https://mcsw.io/a",
            "https://localhost/a",
            "https://cdn.bangbang93.com:8080/a",
            "https://user@cdn.mcsw.io/a",
            "https://@cdn.mcsw.io/a",
            "https://cdn.sakura.sld.tw/a#fragment",
            "https://libraries.minecraft.net/lib.jar",
        ] {
            assert!(mirror_redirect(ASSET, location).is_none());
        }
    }

    #[test]
    fn mirror_errors_fall_back_once_and_resume_from_verified_files() {
        for failure in ["transport", "http", "404", "digest", "size"] {
            let dir = tempfile::tempdir().unwrap();
            let files = [artifact("cached"), artifact("file"), artifact("file")];
            fs::write(dir.path().join("cached"), b"abc").unwrap();
            fs::write(dir.path().join("file"), b"old").unwrap();
            let calls = AtomicUsize::new(0);
            let reports = Mutex::new(Vec::new());
            fetch_with(
                dir.path(),
                &files,
                &AtomicBool::new(false),
                &|n, t, bytes, left| reports.lock().unwrap().push((n, t, bytes, left)),
                MIRRORED,
                &|url| match calls.fetch_add(1, Ordering::Relaxed) {
                    0 => {
                        assert_eq!(*reports.lock().unwrap(), [(1, 3, 0, 3)]);
                        assert_eq!(url, ASSET);
                        match failure {
                            "transport" => Err(Error::ConnectionFailed),
                            "http" => Err(Error::StatusCode(503)),
                            "404" => Err(Error::StatusCode(404)),
                            "digest" => Ok(Response::new(Body::builder().data("bad"))),
                            _ => Ok(Response::new(Body::builder().data("ab"))),
                        }
                    }
                    1 => {
                        assert_eq!(url, files[1].url);
                        Ok(Response::new(Body::builder().data("abc")))
                    }
                    _ => unreachable!(),
                },
            )
            .unwrap();
            assert_eq!(calls.into_inner(), 2);
            assert_eq!(reports.into_inner().unwrap(), [(1, 3, 0, 3), (3, 3, 3, 0)]);
            assert_eq!(fs::read(dir.path().join("file")).unwrap(), b"abc");
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 2);
        }
    }

    #[test]
    fn asset_index_falls_back_and_never_publishes_unverified_bytes() {
        let mut index = artifact("assets/indexes/16.json");
        let path = format!("v1/packages/{}/16.json", index.sha1);
        index.url = format!("https://piston-meta.mojang.com/{path}");
        let mirror = format!("https://bmclapi2.bangbang93.com/{path}");
        for (status, official) in [(404, "abc"), (200, "abc"), (200, "bad")] {
            let dir = tempfile::tempdir().unwrap();
            let target = dir.path().join(&index.path);
            fs::create_dir_all(target.parent().unwrap()).unwrap();
            fs::write(&target, "old").unwrap();
            let calls = AtomicUsize::new(0);
            let result = fetch_with(
                dir.path(),
                std::slice::from_ref(&index),
                &AtomicBool::new(false),
                &|_, _, _, _| {},
                MIRRORED,
                &|url| {
                    assert_eq!(fs::read(&target).unwrap(), b"old");
                    match calls.fetch_add(1, Ordering::Relaxed) {
                        0 => {
                            assert_eq!(url, mirror);
                            Ok(Response::builder()
                                .status(status)
                                .body(Body::builder().data("bad"))?)
                        }
                        1 => {
                            assert_eq!(url, index.url);
                            Ok(Response::new(Body::builder().data(official)))
                        }
                        _ => unreachable!(),
                    }
                },
            );
            assert_eq!(calls.into_inner(), 2);
            assert_eq!(result.is_ok(), official == "abc");
            let expected = if result.is_ok() { b"abc" } else { b"old" };
            assert_eq!(fs::read(target).unwrap(), expected);
        }
    }

    #[test]
    fn cancelling_mirror_failure_skips_official_fallback() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let result = fetch_with(
            dir.path(),
            &[artifact("file")],
            &cancel,
            &|n, t, bytes, left| assert_eq!((n, t, bytes, left), (0, 1, 0, 3)),
            MIRRORED,
            &|url| {
                assert_eq!(url, ASSET);
                cancel.store(true, Ordering::Relaxed);
                Err(Error::ConnectionFailed)
            },
        );
        assert!(result.unwrap_err().contains("cancelled"));
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn worker_rechecks_offline_policy_before_a_retry() {
        let dir = tempfile::tempdir().unwrap();
        let settings = dir.path().join("settings");
        let cache = dir.path().join("cache");
        crate::network::save(
            &settings,
            crate::network::Settings {
                proxy: "direct".into(),
                offline: false,
            },
        )
        .unwrap();
        let caller = thread::current().id();
        let calls = AtomicUsize::new(0);
        let result = crate::network::with_settings(&settings, || {
            fetch_with(
                &cache,
                &[artifact("first")],
                &AtomicBool::new(false),
                &|_, _, _, _| {},
                Policy::Java,
                &|_| {
                    assert_ne!(thread::current().id(), caller);
                    calls.fetch_add(1, Ordering::Relaxed);
                    crate::network::save(
                        &settings,
                        crate::network::Settings {
                            proxy: "direct".into(),
                            offline: true,
                        },
                    )
                    .unwrap();
                    Err(Error::StatusCode(503))
                },
            )
        });
        assert!(result.unwrap_err().contains("offline"));
        assert_eq!(calls.into_inner(), 1);
        assert!(!cache.join("first").exists());
    }

    #[test]
    fn cancellation_stops_redirects_and_transient_retries_at_one_request() {
        for failure in ["redirect", "retry"] {
            let dir = tempfile::tempdir().unwrap();
            let cancel = AtomicBool::new(false);
            let calls = AtomicUsize::new(0);
            let policy = if failure == "redirect" {
                MIRRORED
            } else {
                Policy::Java
            };
            let result = fetch_with(
                dir.path(),
                &[artifact("file")],
                &cancel,
                &|_, _, _, _| {},
                policy,
                &|url| {
                    assert_eq!(calls.fetch_add(1, Ordering::Relaxed), 0);
                    cancel.store(true, Ordering::Relaxed);
                    if failure == "redirect" {
                        assert_eq!(url, ASSET);
                        Ok(Response::builder()
                            .status(302)
                            .header("location", "https://cdn.mcsw.io/next")
                            .body(Body::builder().data("abc"))?)
                    } else {
                        assert_eq!(url, "https://resources.download.minecraft.net/a9/object");
                        Err(Error::StatusCode(503))
                    }
                },
            );
            assert!(result.unwrap_err().contains("cancelled"), "{failure}");
            assert_eq!(calls.into_inner(), 1, "{failure}");
            assert!(!dir.path().join("file").exists());
        }
    }

    #[test]
    fn rejects_unsafe_inputs_before_any_writes_or_requests() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("cache");
        let reject = |bad| {
            assert!(fetch_java(&root, &[artifact("good"), bad], &|_| unreachable!()).is_err());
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
            "https://user@libraries.minecraft.net/file",
            "https://libraries.minecraft.net/file?version=1",
            "https://libraries.minecraft.net/file#fragment",
            "https://bmclapi2.bangbang93.com/file",
            "https://maven.fabricmc.net/file",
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
        fs::hard_link(&target, root.join("shared")).unwrap();
        let calls = AtomicUsize::new(0);
        for path in ["link/new/file", "file", "dangling", "shared"] {
            assert!(
                fetch_java(root, &[artifact(path)], &|_| {
                    calls.fetch_add(1, Ordering::Relaxed);
                    unreachable!()
                })
                .is_err()
            );
        }
        assert!(fetch_java(&root.join("link"), &[artifact("file")], &|_| unreachable!()).is_err());
        assert_eq!(calls.into_inner(), 0);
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
                &|n, t, bytes, left| assert_eq!((n, t, bytes, left), (0, 1, 0, 3)),
                Policy::Java,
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
        fetch_java(dir.path(), &files, &|_| {
            if calls.fetch_add(1, Ordering::Relaxed) == 0 {
                return Err(Error::StatusCode(503));
            }
            Ok(Response::new(Body::builder().data("abc")))
        })
        .unwrap();
        assert_eq!(calls.load(Ordering::Relaxed), 2);
        assert_eq!(fs::read(path).unwrap(), b"abc");
        fetch_java(dir.path(), &files, &|_| unreachable!()).unwrap();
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
                &|n, t, bytes, left| reports.lock().unwrap().push((n, t, bytes, left)),
                Policy::Java,
                &|_| {
                    assert!(!cached);
                    Ok(Response::new(Body::builder().data("abc")))
                },
            )
            .unwrap();
            let total = files.len();
            let mut reports = reports.lock().unwrap();
            if cached {
                assert_eq!(*reports, [(total, total, 0, 0)]);
            } else {
                let expected =
                    (0..=total).map(|n| (n, total, n as u64 * 3, (total - n) as u64 * 3));
                assert!(reports.iter().copied().eq(expected));
            }
            reports.clear();
        }
    }

    #[test]
    fn rejects_an_overflowing_budget_before_requests() {
        let dir = tempfile::tempdir().unwrap();
        let mut large = artifact("large");
        large.size = u64::MAX;
        let result = fetch_java(dir.path(), &[large, artifact("small")], &|_| unreachable!());
        assert!(result.unwrap_err().contains("overflow"));
    }

    #[test]
    fn cancellation_from_initial_report_prevents_requests() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(false);
        let result = fetch_with(
            dir.path(),
            &[artifact("file")],
            &cancel,
            &|n, t, bytes, left| {
                assert_eq!((n, t, bytes, left), (0, 1, 0, 3));
                cancel.store(true, Ordering::Relaxed);
            },
            MIRRORED,
            &|_| unreachable!(),
        );
        assert!(result.unwrap_err().contains("cancelled"));
    }

    #[test]
    fn cancellation_prevents_requests_and_publication() {
        let dir = tempfile::tempdir().unwrap();
        let cancel = AtomicBool::new(true);
        let files = [artifact("file")];
        let run = |request: &Request<'_>| {
            fetch_with(
                dir.path(),
                &files,
                &cancel,
                &|n, t, bytes, left| assert_eq!((n, t, bytes, left), (0, 1, 0, 3)),
                Policy::Java,
                request,
            )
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
