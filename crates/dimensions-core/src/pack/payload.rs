use super::{Payload, agent, check, directory, output, request_error, transfer};
use std::{
    fs::File,
    io::{self, ErrorKind, Seek, Write},
    path::Path,
    sync::atomic::AtomicBool,
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;
use ureq::Body;
use url::Url;

pub struct Progress<'a> {
    pub done: usize,
    pub total: usize,
    pub file: Option<&'a str>,
    pub file_done: u32,
    pub file_total: u32,
}

pub(super) struct Meter<'a> {
    send: &'a dyn Fn(Progress<'_>),
    done: usize,
    total: usize,
    bytes: u32,
    last: Instant,
}

impl<'a> Meter<'a> {
    pub(super) fn new(total: usize, send: &'a dyn Fn(Progress<'_>)) -> Self {
        send(Progress {
            done: 0,
            total,
            file: None,
            file_done: 0,
            file_total: 0,
        });
        Self {
            done: 0,
            total,
            bytes: 0,
            last: Instant::now(),
            send,
        }
    }
    fn emit(&mut self, path: &str, size: u64) {
        (self.send)(Progress {
            done: self.done,
            total: self.total,
            file: Some(path),
            file_done: self.bytes,
            file_total: size as u32,
        });
        self.last = Instant::now();
    }
    pub(super) fn start(&mut self, path: &str, size: u64) {
        self.bytes = 0;
        self.emit(path, size);
    }
    pub(super) fn advance(&mut self, path: &str, size: u64, bytes: usize) {
        self.bytes += bytes as u32;
        // Reserve the final byte event until both checksum and publication succeed.
        if self.bytes < size as u32 && self.last.elapsed() >= Duration::from_millis(60) {
            self.emit(path, size);
        }
    }
    pub(super) fn complete(&mut self, path: &str, size: u64) {
        self.done += 1;
        self.bytes = size as u32;
        self.emit(path, size);
    }
}

pub(super) type Get<'a> = dyn Fn(&str) -> io::Result<Body> + 'a;

fn transport(provider: &str, e: ureq::Error) -> io::Error {
    let retry = crate::network::transient(&e)
        || matches!(
            e,
            ureq::Error::StatusCode(408 | 429 | 500 | 502 | 503 | 504)
        );
    io::Error::new(
        if retry {
            ErrorKind::WouldBlock
        } else {
            ErrorKind::Other
        },
        format!("request: {}", request_error(provider, e)),
    )
}

fn request(
    provider: &str,
    cancel: &AtomicBool,
    allowed: fn(&str) -> bool,
    url: &str,
    mut fetch: impl FnMut(&str) -> Result<ureq::http::Response<Body>, ureq::Error>,
) -> io::Result<Body> {
    let mut next = Url::parse(url).map_err(|_| io::Error::other("Invalid download URL"))?;
    for _ in 0..=4 {
        check(cancel)?;
        if !allowed(next.as_str()) {
            return Err(io::Error::other("redirect: untrusted destination"));
        }
        let response = fetch(next.as_str()).map_err(|e| transport(provider, e))?;
        let status = response.status().as_u16();
        match status {
            200 => return Ok(response.into_body()),
            301 | 302 | 303 | 307 | 308 => {
                next = response
                    .headers()
                    .get("location")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| next.join(s).ok())
                    .ok_or_else(|| {
                        io::Error::other(format!(
                            "redirect: HTTP {status} without a valid Location"
                        ))
                    })?;
            }
            _ => return Err(transport(provider, ureq::Error::StatusCode(status))),
        }
    }
    Err(io::Error::other("redirect: too many redirects"))
}

pub(super) fn client<'a>(
    provider: &'static str,
    allowed: fn(&str) -> bool,
    cancel: &'a AtomicBool,
) -> impl Fn(&str) -> io::Result<Body> + 'a {
    let agent = agent();
    move |url| {
        request(provider, cancel, allowed, url, |next| {
            crate::network::content_get(&agent, next)
        })
    }
}

// Body reader errors may carry URLs or signed query parameters. Keep only
// their category, leaving locally generated size and checksum details intact.
struct ResponseReader<R>(R);

impl<R: io::Read> io::Read for ResponseReader<R> {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        self.0.read(bytes).map_err(|e| {
            if let Some(source) = e
                .get_ref()
                .and_then(|inner| inner.downcast_ref::<ureq::Error>())
            {
                if matches!(source, ureq::Error::Timeout(_)) {
                    return ErrorKind::TimedOut.into();
                }
                if crate::network::transient(source) {
                    return ErrorKind::ConnectionReset.into();
                }
            }
            e.kind().into()
        })
    }
}

struct Count<'a, 'b, W> {
    output: &'a mut W,
    meter: &'a mut Meter<'b>,
    path: &'a str,
    size: u64,
    local_error: Option<ErrorKind>,
}
impl<W: Write> Write for Count<'_, '_, W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        match self.output.write(bytes) {
            Ok(n) => {
                self.meter.advance(self.path, self.size, n);
                Ok(n)
            }
            Err(e) => {
                self.local_error = Some(e.kind());
                Err(io::Error::new(e.kind(), format!("write: {}", e.kind())))
            }
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        self.output.flush().map_err(|e| {
            self.local_error = Some(e.kind());
            io::Error::new(e.kind(), format!("write: {}", e.kind()))
        })
    }
}

struct AttemptError {
    error: io::Error,
    local: bool,
}

fn retryable(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        ErrorKind::WouldBlock
            | ErrorKind::TimedOut
            | ErrorKind::UnexpectedEof
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::BrokenPipe
            | ErrorKind::Interrupted
    )
}

const MAX_SOURCES: usize = 16;
const EXTRA_TRANSIENT_RETRIES: usize = 2;

trait Stage: Write + Seek {
    fn clear(&mut self) -> io::Result<()>;
}

impl Stage for File {
    fn clear(&mut self) -> io::Result<()> {
        self.set_len(0)?;
        self.rewind()
    }
}

fn next_unique(urls: &[String], start: usize) -> Option<usize> {
    (start..urls.len()).find(|&candidate| {
        !urls[..candidate]
            .iter()
            .any(|previous| previous == &urls[candidate])
    })
}

fn next_transient(mask: u16, start: usize, sources: usize) -> Option<usize> {
    (0..sources)
        .map(|offset| (start + offset) % sources)
        .find(|source| mask & (1 << source) != 0)
}

fn fetch(
    file: &impl Payload,
    get: &Get<'_>,
    staged: &mut impl Stage,
    cancel: &AtomicBool,
    meter: &mut Meter<'_>,
) -> io::Result<()> {
    let urls = file.urls();
    debug_assert!((1..=MAX_SOURCES).contains(&urls.len()));
    let mut source =
        next_unique(urls, 0).ok_or_else(|| io::Error::other("download: no available source"))?;
    let mut next_initial = source + 1;
    let mut transient_sources = 0u16;
    let mut retry_cursor = 0;
    let mut extra_retries = 0;
    let mut total_attempts = 0;
    loop {
        check(cancel)?;
        total_attempts += 1;
        let result = get(&urls[source])
            .map_err(|error| AttemptError {
                error,
                local: false,
            })
            .and_then(|body| {
                let mut writer = Count {
                    output: &mut *staged,
                    meter,
                    path: file.path(),
                    size: file.size(),
                    local_error: None,
                };
                let verified = file.verify(ResponseReader(body.into_reader()), &mut writer, cancel);
                let local = writer.local_error.is_some();
                verified.map_err(|e| {
                    let error = if local || cancel.load(std::sync::atomic::Ordering::Relaxed) {
                        e
                    } else {
                        let detail = match e.kind() {
                            ErrorKind::InvalidData => format!("verify: {e}"),
                            ErrorKind::UnexpectedEof => format!(
                                "transfer: length mismatch: expected {} bytes, received {}",
                                file.size(),
                                meter.bytes
                            ),
                            ErrorKind::TimedOut => "transfer: response read timed out".into(),
                            _ => format!("transfer: {e}"),
                        };
                        io::Error::new(e.kind(), detail)
                    };
                    AttemptError { error, local }
                })
            });
        let failure = match result {
            Ok(()) => return Ok(()),
            Err(failure) => failure,
        };
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return check(cancel);
        }
        if failure.local {
            return Err(failure.error);
        }
        let error = failure.error;
        let bit = 1 << source;
        if retryable(&error) {
            transient_sources |= bit;
        } else {
            transient_sources &= !bit;
        }
        check(cancel)?;
        let mut retry = false;
        if let Some(next) = next_unique(urls, next_initial) {
            source = next;
            next_initial = next + 1;
        } else if extra_retries < EXTRA_TRANSIENT_RETRIES {
            let Some(next) = next_transient(transient_sources, retry_cursor, urls.len()) else {
                return Err(io::Error::new(
                    error.kind(),
                    format!("{error} (attempt {total_attempts})"),
                ));
            };
            source = next;
            retry_cursor = (next + 1) % urls.len();
            extra_retries += 1;
            retry = true;
        } else {
            return Err(io::Error::new(
                error.kind(),
                format!("{error} (attempt {total_attempts})"),
            ));
        }
        if retry {
            for _ in 0..extra_retries * 4 {
                check(cancel)?;
                std::thread::sleep(Duration::from_millis(50));
            }
        }
        staged.clear()?;
        meter.start(file.path(), file.size());
    }
}

fn publish(
    mut staged: NamedTempFile,
    path: &Path,
    size: u64,
    cancel: &AtomicBool,
    consume: impl FnMut(&[u8]) -> io::Result<()>,
) -> io::Result<()> {
    staged.rewind()?;
    check(cancel)?;
    let input = staged
        .persist(path)
        .map_err(|e| io::Error::other(format!("cache publish: {}", e.error.kind())))?;
    transfer(input, size, cancel, consume)
}

pub(super) fn install(
    file: &impl Payload,
    get: &Get<'_>,
    cache: &Path,
    game: &Path,
    cancel: &AtomicBool,
    meter: &mut Meter<'_>,
) -> io::Result<()> {
    let folder = cache.join("pack-files");
    directory(&folder)?;
    let path = folder.join(file.key());
    let mut destination = output(game, file.path())?;
    meter.start(file.path(), file.size());
    check(cancel)?;
    // Rehash while copying. Never hard-link a writable instance to the cache.
    match crate::worlds::open_file(&path, false) {
        Ok(cached) => {
            let mut copy = Count {
                output: &mut destination,
                meter,
                path: file.path(),
                size: file.size(),
                local_error: None,
            };
            let verified = file.verify(cached, &mut copy, cancel);
            let local_error = copy.local_error;
            match verified {
                Ok(()) => return Ok(()),
                Err(e) if local_error.is_some() => return Err(e),
                Err(e) if matches!(e.kind(), ErrorKind::UnexpectedEof | ErrorKind::InvalidData) => {
                    destination.set_len(0)?;
                    destination.rewind()?;
                    meter.start(file.path(), file.size());
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => return Err(e),
                Err(e) => {
                    return Err(io::Error::new(
                        e.kind(),
                        format!("cache read: {}", e.kind()),
                    ));
                }
            }
        }
        Err(e) if e.kind() == ErrorKind::NotFound => (),
        Err(e) => return Err(io::Error::new(e.kind(), format!("cache open: {e}"))),
    }
    if crate::download::offline() {
        return Err(io::Error::other("offline: no verified cached file"));
    }
    let mut staged = NamedTempFile::new_in(&folder)?;
    fetch(file, get, staged.as_file_mut(), cancel, meter)?;
    publish(staged, &path, file.size(), cancel, |chunk| {
        destination.write_all(chunk)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use sha1::Sha1;
    use sha2::{Digest, Sha512};
    use std::{cell::Cell, fs, io::Read, sync::atomic::Ordering};
    use ureq::http::Response;

    fn file(urls: &[&str]) -> super::super::Download {
        serde_json::from_value(json!({
            "path": "mods/item.jar",
            "fileSize": 3,
            "downloads": urls,
            "env": {"client": "required", "server": "required"},
            "hashes": {
                "sha1": format!("{:x}", Sha1::digest(b"abc")),
                "sha512": format!("{:x}", Sha512::digest(b"abc"))
            }
        }))
        .unwrap()
    }

    fn run(
        file: &super::super::Download,
        get: &Get<'_>,
        root: &Path,
        cancel: &AtomicBool,
    ) -> io::Result<()> {
        let progress = |_: Progress<'_>| {};
        let mut meter = Meter::new(1, &progress);
        install(
            file,
            get,
            &root.join("cache"),
            &root.join("game"),
            cancel,
            &mut meter,
        )
    }

    #[test]
    fn cancelled_redirect_stops_before_the_next_request() {
        let cancel = AtomicBool::new(false);
        let calls = Cell::new(0);
        let error = request(
            "Test",
            &cancel,
            |_| true,
            "https://one.test/item",
            |_| {
                calls.set(calls.get() + 1);
                cancel.store(true, Ordering::Relaxed);
                Ok(Response::builder()
                    .status(302)
                    .header("location", "https://two.test/item")
                    .body(Body::builder().data([]))
                    .unwrap())
            },
        )
        .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Interrupted);
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn interrupted_reads_have_a_per_source_budget_and_cancel_stops_retry() {
        struct Interrupted;
        impl Read for Interrupted {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                Err(ErrorKind::Interrupted.into())
            }
        }

        let root = tempfile::tempdir().unwrap();
        let calls = Cell::new(0);
        let error = run(
            &file(&[
                "https://one.test/item",
                "https://one.test/item",
                "https://two.test/item",
            ]),
            &|_: &str| {
                calls.set(calls.get() + 1);
                Ok(Body::builder().reader(Interrupted))
            },
            root.path(),
            &AtomicBool::new(false),
        )
        .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Interrupted);
        // Each distinct source is tried once before the two shared retries.
        assert_eq!(calls.get(), 4);

        struct Cancelled(std::sync::Arc<AtomicBool>);
        impl Read for Cancelled {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                self.0.store(true, Ordering::Relaxed);
                Err(ErrorKind::Interrupted.into())
            }
        }
        let root = tempfile::tempdir().unwrap();
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let calls = Cell::new(0);
        let error = run(
            &file(&["https://one.test/item", "https://two.test/item"]),
            &|_: &str| {
                calls.set(calls.get() + 1);
                Ok(Body::builder().reader(Cancelled(cancel.clone())))
            },
            root.path(),
            cancel.as_ref(),
        )
        .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Interrupted);
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn hash_mismatch_switches_source_without_transient_retries() {
        let root = tempfile::tempdir().unwrap();
        let calls = Cell::new(0);
        run(
            &file(&["https://one.test/item", "https://two.test/item"]),
            &|_: &str| {
                calls.set(calls.get() + 1);
                Ok(Body::builder().data(if calls.get() == 1 {
                    &b"abd"[..]
                } else {
                    &b"abc"[..]
                }))
            },
            root.path(),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(calls.get(), 2);
        assert_eq!(
            fs::read(root.path().join("game/mods/item.jar")).unwrap(),
            b"abc"
        );

        let root = tempfile::tempdir().unwrap();
        let calls = Cell::new(0);
        assert!(
            run(
                &file(&["https://one.test/item"]),
                &|_: &str| {
                    calls.set(calls.get() + 1);
                    Ok(Body::builder().data(b"abd"))
                },
                root.path(),
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn successful_request_followed_by_local_write_failure_does_not_switch_source() {
        struct Denied;
        impl Write for Denied {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(ErrorKind::PermissionDenied.into())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        impl Seek for Denied {
            fn seek(&mut self, _: io::SeekFrom) -> io::Result<u64> {
                panic!("a local write error must not reset the staging file")
            }
        }
        impl Stage for Denied {
            fn clear(&mut self) -> io::Result<()> {
                panic!("a local write error must not retry")
            }
        }

        let calls = Cell::new(0);
        let progress = |_: Progress<'_>| {};
        let mut meter = Meter::new(1, &progress);
        let error = fetch(
            &file(&["https://one.test/item", "https://two.test/item"]),
            &|_: &str| {
                calls.set(calls.get() + 1);
                Ok(Body::builder().data(b"abc"))
            },
            &mut Denied,
            &AtomicBool::new(false),
            &mut meter,
        )
        .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::PermissionDenied);
        assert_eq!(calls.get(), 1);
    }

    #[test]
    fn local_target_failure_makes_no_requests() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("game")).unwrap();
        fs::write(root.path().join("game/mods"), b"not a directory").unwrap();
        let calls = Cell::new(0);
        assert!(
            run(
                &file(&["https://one.test/item", "https://two.test/item"]),
                &|_: &str| {
                    calls.set(calls.get() + 1);
                    Ok(Body::builder().data(b"abc"))
                },
                root.path(),
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert_eq!(calls.get(), 0);
    }

    #[test]
    fn cancellation_guards_publication_but_keeps_an_already_published_cache() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("cached");
        let mut staged = NamedTempFile::new_in(root.path()).unwrap();
        staged.write_all(b"abc").unwrap();
        let cancel = AtomicBool::new(true);
        assert_eq!(
            publish(staged, &path, 3, &cancel, |_| Ok(()))
                .unwrap_err()
                .kind(),
            ErrorKind::Interrupted
        );
        assert!(!path.exists());

        let path = root.path().join("published");
        let bytes = vec![7; 64 * 1024 + 1];
        let mut staged = NamedTempFile::new_in(root.path()).unwrap();
        staged.write_all(&bytes).unwrap();
        let cancel = AtomicBool::new(false);
        let calls = Cell::new(0);
        let error = publish(staged, &path, bytes.len() as u64, &cancel, |_| {
            calls.set(calls.get() + 1);
            cancel.store(true, Ordering::Relaxed);
            Ok(())
        })
        .unwrap_err();
        assert_eq!(error.kind(), ErrorKind::Interrupted);
        assert_eq!(calls.get(), 1);
        assert_eq!(fs::read(path).unwrap(), bytes);
    }
}
