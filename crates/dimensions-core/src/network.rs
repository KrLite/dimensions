use std::{
    cell::RefCell,
    collections::VecDeque,
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    sync::Mutex,
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use tempfile::NamedTempFile;
use ureq::{
    Agent, Body, Proxy, SendBody,
    config::ConfigBuilder,
    http::{Request, Response},
    middleware::MiddlewareNext,
    typestate::AgentScope,
};
use url::Url;

use crate::preferences::checked_metadata;

mod mirror;
pub use mirror::{mirror, set_mirror};

#[cfg(test)]
mod tests;

const FILE: &str = "network.json";
const INVALID: &str = "Invalid download network settings";
const INVALID_PROXY: &str =
    "Use an HTTP or HTTPS proxy without credentials, path, query or fragment";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Settings {
    /// Empty or "system" inherits ureq's proxy settings; "direct" bypasses them.
    pub proxy: String,
    pub offline: bool,
}

#[derive(Default)]
enum Routing {
    #[default]
    System,
    Direct,
    Explicit(Proxy),
}

#[derive(Default)]
struct Policy {
    root: PathBuf,
    routing: Routing,
    offline: bool,
}

impl Settings {
    fn policy(&self) -> Result<Policy, String> {
        let routing = match self.proxy.as_str() {
            "" | "system" => Routing::System,
            "direct" => Routing::Direct,
            value => Routing::Explicit(proxy(value).ok_or(INVALID_PROXY)?),
        };
        Ok(Policy {
            root: PathBuf::new(),
            routing,
            offline: self.offline,
        })
    }
}

fn proxy(value: &str) -> Option<Proxy> {
    // Check the raw authority before URL parsing normalizes empty userinfo and dot paths.
    let (scheme, rest) = value.split_once("://")?;
    let authority = rest.strip_suffix('/').unwrap_or(rest);
    if !(scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https"))
        || value.len() > 2048
        || value.contains(|c: char| c.is_control() || c.is_whitespace())
        || authority.contains(['@', '/', '\\', '?', '#', '%'])
        || authority.ends_with(':')
    {
        return None;
    }
    let url = Url::parse(value).ok()?;
    if !url.has_host() || url.port() == Some(0) {
        return None;
    }
    Proxy::new(url.as_str()).ok()
}

fn settings_file(path: &Path) -> Result<Option<fs::Metadata>, String> {
    match checked_metadata(path) {
        Ok(meta) if meta.is_file() => Ok(Some(meta)),
        Ok(_) => Err(INVALID.into()),
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.to_string()),
    }
}

fn read(root: &Path) -> Result<(Settings, Policy), String> {
    let path = root.join(FILE);
    let settings = match settings_file(&path)? {
        None => Settings::default(),
        Some(meta) if meta.len() <= 4096 => {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            serde_json::from_slice(&bytes).map_err(|_| INVALID)?
        }
        Some(_) => return Err(INVALID.into()),
    };
    let policy = settings.policy()?;
    Ok((settings, policy))
}

pub fn load(root: &Path) -> Result<Settings, String> {
    read(root).map(|(settings, _)| settings)
}

pub fn save(root: &Path, value: Settings) -> Result<(), String> {
    value.policy()?;
    let path = root.join(FILE);
    settings_file(&path)?;
    fs::create_dir_all(root).map_err(|e| e.to_string())?;
    let mut staged = NamedTempFile::new_in(root).map_err(|e| e.to_string())?;
    serde_json::to_writer(&mut staged, &value).map_err(|e| e.to_string())?;
    staged.as_file().sync_all().map_err(|e| e.to_string())?;
    staged.persist(path).map_err(|e| e.error.to_string())?;
    Ok(())
}

thread_local! {
    static CURRENT: RefCell<Policy> = const {
        RefCell::new(Policy { root: PathBuf::new(), routing: Routing::System, offline: false })
    };
}

pub fn with_settings<T>(
    root: &Path,
    action: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    struct Restore(Policy);

    impl Drop for Restore {
        fn drop(&mut self) {
            CURRENT.set(std::mem::take(&mut self.0));
        }
    }

    let (_, mut policy) = read(root)?;
    policy.root = root.to_owned();
    let _restore = Restore(CURRENT.replace(policy));
    action()
}

pub(crate) fn offline() -> bool {
    CURRENT.with_borrow(|policy| policy.offline)
}

// Refuse every method before DNS, including provider requests that must not replay
// cached authorization. Verified artifact caches are handled by their owners.
fn block(_: Request<SendBody>, _: MiddlewareNext) -> Result<Response<Body>, ureq::Error> {
    Err(io::Error::other("Downloads are offline").into())
}

pub(crate) fn builder() -> ConfigBuilder<AgentScope> {
    let builder = Agent::config_builder().https_only(true).max_redirects(0);
    if crate::download::offline() {
        return builder.proxy(None).middleware(block);
    }
    CURRENT.with_borrow(|policy| match &policy.routing {
        Routing::System => builder,
        Routing::Direct => builder.proxy(None),
        Routing::Explicit(proxy) => builder.proxy(Some(proxy.clone())),
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Client {
    Metadata,
    Content,
}

struct Pool {
    root: PathBuf,
    client: Client,
    agent: Agent,
}

// FRB uses different workers for successive calls. Keep the TLS/HTTP pool, not
// response bodies or authorization headers. Never hold this lock during I/O.
static POOLS: Mutex<VecDeque<Pool>> = Mutex::new(VecDeque::new());

pub(crate) fn pooled(client: Client) -> Agent {
    let timeout = Some(Duration::from_secs(10));
    let config = builder()
        .timeout_connect(timeout)
        .timeout_resolve(timeout)
        .timeout_per_write(timeout)
        .timeout_per_read(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_global((client == Client::Metadata).then_some(Duration::from_secs(20)))
        .max_idle_age(Duration::from_secs(45))
        .build();
    if crate::download::offline() {
        return Agent::new_with_config(config);
    }
    CURRENT.with_borrow(|policy| {
        let mut pools = POOLS.lock().unwrap();
        let pool = if let Some(i) = pools.iter().position(|p| {
            p.root == policy.root
                && p.client == client
                && p.agent.config().proxy() == config.proxy()
        }) {
            pools.remove(i).unwrap()
        } else {
            if pools.len() >= 8 {
                pools.pop_back();
            }
            Pool {
                root: policy.root.clone(),
                client,
                agent: Agent::new_with_config(config),
            }
        };
        let agent = pool.agent.clone();
        pools.push_front(pool);
        agent
    })
}

pub(crate) fn metadata_agent() -> Agent {
    pooled(Client::Metadata)
}

// Bound API stalls separately from archive transfers. Retrying only the GET
// handshake handles sockets a provider closed while idle, without replaying POSTs.
pub(crate) fn catalog_get(
    mut get: impl FnMut() -> Result<Response<Body>, ureq::Error>,
) -> Result<Response<Body>, ureq::Error> {
    let start = Instant::now();
    match get() {
        Err(e) if transient(&e) && start.elapsed() < Duration::from_secs(15) => get(),
        result => result,
    }
}

pub(crate) fn content_get(agent: &Agent, url: &str) -> Result<Response<Body>, ureq::Error> {
    let request = || {
        agent.get(url).header(
            "User-Agent",
            concat!(
                "deltaiota/Dimensions/",
                env!("CARGO_PKG_VERSION"),
                " (https://github.com/deltaiota/Dimensions)"
            ),
        )
    };
    if url.starts_with("https://api.modrinth.com/") {
        catalog_get(|| {
            request()
                .config()
                .timeout_per_read(Some(Duration::from_secs(12)))
                .timeout_global(Some(Duration::from_secs(25)))
                .build()
                .call()
        })
    } else {
        request().header("Accept-Encoding", "identity").call()
    }
}

pub(crate) fn catalog_response<T: serde::de::DeserializeOwned>(
    provider: &str,
    invalid: &str,
    limit: u64,
    mut get: impl FnMut() -> Result<Body, String>,
) -> Result<T, String> {
    let started = Instant::now();
    let read = |mut body: Body| body.with_config().limit(limit).read_to_vec();
    let bytes = match read(get()?) {
        Err(e) if transient(&e) && started.elapsed() < Duration::from_secs(15) => read(get()?),
        result => result,
    }
    .map_err(|e| format!("{provider} response read failed: {e}"))?;
    serde_json::from_slice(&bytes).map_err(|_| invalid.into())
}

pub(crate) fn transient(e: &ureq::Error) -> bool {
    match e {
        ureq::Error::Timeout(_) | ureq::Error::ConnectionFailed => true,
        ureq::Error::Io(e) => matches!(
            e.kind(),
            ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::BrokenPipe
                | ErrorKind::UnexpectedEof
                | ErrorKind::TimedOut
        ),
        _ => false,
    }
}

pub fn cache_size(root: &Path) -> Result<u64, String> {
    runtime_size(root).map_err(|e| e.to_string())
}

fn runtime_size(root: &Path) -> io::Result<u64> {
    let runtime = root.join("runtime");
    match checked_metadata(&runtime) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(0),
        result => result?,
    };
    let mut pending = vec![runtime];
    let mut bytes = 0u64;
    while let Some(dir) = pending.pop() {
        for entry in fs::read_dir(dir)? {
            let entry = entry?;
            let meta = match entry.metadata() {
                // A download can publish its temporary file during this walk.
                Err(e) if e.kind() == ErrorKind::NotFound => continue,
                result => result?,
            };
            #[cfg(windows)]
            if std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0 {
                continue;
            }
            // DirEntry::metadata does not follow links, including those in the JRE.
            if meta.is_dir() {
                pending.push(entry.path());
            } else if meta.is_file() {
                bytes = bytes
                    .checked_add(meta.len())
                    .ok_or_else(|| io::Error::other("Cache size overflow"))?;
            }
        }
    }
    Ok(bytes)
}
