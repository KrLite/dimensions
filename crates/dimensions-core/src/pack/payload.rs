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

pub(super) fn client(
    provider: &'static str,
    allowed: fn(&str) -> bool,
) -> impl Fn(&str) -> io::Result<Body> {
    let agent = agent();
    move |url| {
        let mut next = Url::parse(url).map_err(|_| io::Error::other("Invalid download URL"))?;
        for _ in 0..=4 {
            if !allowed(next.as_str()) {
                return Err(io::Error::other("redirect: untrusted destination"));
            }
            let response = crate::network::content_get(&agent, next.as_str())
                .map_err(|e| transport(provider, e))?;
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

struct Count<'a, 'b> {
    output: &'a mut File,
    meter: &'a mut Meter<'b>,
    path: &'a str,
    size: u64,
}
impl Write for Count<'_, '_> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let n = self
            .output
            .write(bytes)
            .map_err(|e| io::Error::other(format!("write: {}", e.kind())))?;
        self.meter.advance(self.path, self.size, n);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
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
    )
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
            let copy = Count {
                output: &mut destination,
                meter,
                path: file.path(),
                size: file.size(),
            };
            match file.verify(cached, copy, cancel) {
                Ok(()) => return Ok(()),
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
    let mut attempt = 0;
    let mut source = 0;
    loop {
        check(cancel)?;
        attempt += 1;
        let result = get(&file.urls()[source]).and_then(|body| {
            let writer = Count {
                output: staged.as_file_mut(),
                meter,
                path: file.path(),
                size: file.size(),
            };
            file.verify(ResponseReader(body.into_reader()), writer, cancel)
                .map_err(|e| {
                    let detail = match e.kind() {
                        ErrorKind::Interrupted => return e,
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
                })
        });
        match result {
            Ok(()) => break,
            Err(e) if e.kind() == ErrorKind::Interrupted => return Err(e),
            Err(e) => {
                if source + 1 < file.urls().len() {
                    source += 1;
                } else if attempt < 3 && retryable(&e) {
                    for _ in 0..attempt * 4 {
                        check(cancel)?;
                        std::thread::sleep(Duration::from_millis(50));
                    }
                } else {
                    return Err(io::Error::new(e.kind(), format!("{e} (attempt {attempt})")));
                }
                staged.as_file_mut().set_len(0)?;
                staged.rewind()?;
                meter.start(file.path(), file.size());
            }
        }
    }
    staged.rewind()?;
    let input = staged
        .persist(&path)
        .map_err(|e| io::Error::other(format!("cache publish: {}", e.error.kind())))?;
    transfer(input, file.size(), cancel, |chunk| {
        destination.write_all(chunk)
    })
}
