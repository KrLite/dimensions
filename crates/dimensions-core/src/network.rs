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
    config::{Config, ConfigBuilder},
    http::{Request, Response, Uri},
    middleware::{Middleware, MiddlewareNext},
    typestate::AgentScope,
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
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

#[derive(Clone, Default)]
enum Routing {
    #[default]
    System,
    Direct,
    Explicit(Proxy),
}

#[derive(Clone, Default)]
struct Policy {
    root: PathBuf,
    routing: Routing,
    route: String,
    offline: bool,
    repair: bool,
}

#[derive(Clone)]
struct Snapshot {
    root: PathBuf,
    route: String,
    offline: bool,
    repair: bool,
}

impl Middleware for Snapshot {
    fn handle(
        &self,
        request: Request<SendBody>,
        next: MiddlewareNext,
    ) -> Result<Response<Body>, ureq::Error> {
        validate_snapshot(self)?;
        next.handle(request)
    }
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
            route: self.proxy.clone(),
            offline: self.offline,
            repair: false,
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
        RefCell::new(Policy {
            root: PathBuf::new(),
            routing: Routing::System,
            route: String::new(),
            offline: false,
            repair: false,
        })
    };
}

#[derive(Clone)]
pub(crate) struct Context {
    policy: Policy,
}

impl Context {
    pub(crate) fn run<T>(&self, action: impl FnOnce() -> T) -> T {
        struct Restore(Policy);

        impl Drop for Restore {
            fn drop(&mut self) {
                CURRENT.set(std::mem::take(&mut self.0));
            }
        }

        let _restore = Restore(CURRENT.replace(self.policy.clone()));
        action()
    }
}

pub(crate) fn capture() -> Context {
    CURRENT.with_borrow(|policy| Context {
        policy: policy.clone(),
    })
}

pub(crate) fn data_root() -> Option<PathBuf> {
    CURRENT.with_borrow(|policy| (!policy.root.as_os_str().is_empty()).then(|| policy.root.clone()))
}

/// Re-read the active root immediately before an outbound request. This makes
/// an offline or routing change invalidate work that was queued under an older snapshot.
pub(crate) fn refresh() -> Result<(), String> {
    let Some(root) = data_root() else {
        return Ok(());
    };
    let (_, mut policy) = read(&root)?;
    policy.repair = policy.offline && CURRENT.with_borrow(|old| old.repair);
    policy.root = root;
    CURRENT.set(policy);
    Ok(())
}

pub fn with_settings<T>(
    root: &Path,
    action: impl FnOnce() -> Result<T, String>,
) -> Result<T, String> {
    with_installation_policy(root, false, action)
}

// One explicit repair can use the network for this installation only. The
// persisted policy and unrelated requests (including other workers) stay intact.
pub(crate) fn with_installation_policy<T>(
    root: &Path,
    repair: bool,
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
    policy.repair = repair && policy.offline;
    let _restore = Restore(CURRENT.replace(policy));
    action()
}

pub(crate) fn offline() -> bool {
    CURRENT.with_borrow(|policy| policy.offline && !policy.repair)
}

fn policy_error(message: &str) -> ureq::Error {
    io::Error::new(
        ErrorKind::PermissionDenied,
        crate::operation::fail("policy", message),
    )
    .into()
}

fn validate_snapshot(snapshot: &Snapshot) -> Result<(), ureq::Error> {
    if snapshot.root.as_os_str().is_empty() {
        return if snapshot.offline {
            Err(policy_error("Downloads are offline"))
        } else {
            Ok(())
        };
    }
    let (settings, _) = read(&snapshot.root).map_err(|e| policy_error(&e))?;
    if settings.offline
        && !(snapshot.repair
            && CURRENT.with_borrow(|policy| policy.repair && policy.root == snapshot.root))
    {
        return Err(policy_error("Downloads are offline"));
    }
    if snapshot.offline || settings.proxy != snapshot.route {
        return Err(policy_error("Download network settings changed"));
    }
    Ok(())
}

pub(crate) fn builder() -> ConfigBuilder<AgentScope> {
    let builder = Agent::config_builder().https_only(true).max_redirects(0);
    CURRENT.with_borrow(|policy| {
        let snapshot = Snapshot {
            root: policy.root.clone(),
            route: policy.route.clone(),
            offline: crate::download::offline(),
            repair: policy.repair,
        };
        let offline = snapshot.offline;
        let builder = builder.middleware(snapshot);
        if offline {
            return builder.proxy(None);
        }
        match &policy.routing {
            Routing::System => builder,
            Routing::Direct => builder.proxy(None),
            Routing::Explicit(proxy) => builder.proxy(Some(proxy.clone())),
        }
    })
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Client {
    Metadata,
    Content,
    Media,
}

#[derive(Debug, Default)]
struct MediaResolver(DefaultResolver);

impl Resolver for MediaResolver {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let addresses = self.0.resolve(uri, config, timeout)?;
        let host = uri.authority().map(|authority| authority.host());
        if config
            .proxy()
            .zip(host)
            .is_some_and(|(proxy, host)| proxy.host().eq_ignore_ascii_case(host))
        {
            return Ok(addresses);
        }
        let mut public = self.empty();
        for address in &addresses {
            if public_ip(address.ip()) {
                public.push(*address);
            }
        }
        if public.is_empty() {
            Err(ureq::Error::HostNotFound)
        } else {
            Ok(public)
        }
    }
}

fn public_ip(address: std::net::IpAddr) -> bool {
    match address {
        std::net::IpAddr::V4(address) => {
            let [a, b, c, d] = address.octets();
            if a == 198 && matches!(b, 18 | 19) {
                // TUN proxies synthesize this range; TLS still authenticates the DNS name.
                return true;
            }
            !address.is_private()
                && !address.is_loopback()
                && !address.is_link_local()
                && !address.is_multicast()
                && !address.is_unspecified()
                && !matches!(
                    (a, b, c, d),
                    (0, _, _, _)
                        | (100, 64..=127, _, _)
                        | (192, 0, 0 | 2, _)
                        | (192, 88, 99, _)
                        | (198, 51, 100, _)
                        | (203, 0, 113, _)
                        | (240..=255, _, _, _)
                )
        }
        std::net::IpAddr::V6(address) => {
            let segments = address.segments();
            segments[0] & 0xe000 == 0x2000
                && !(segments[0] == 0x2001
                    && (segments[1] == 0x0db8
                        || segments[1] == 0x0002
                        || (0x0010..=0x001f).contains(&segments[1])))
        }
    }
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
    // Never cache an agent whose middleware carries one-shot permission.
    if crate::download::offline() || CURRENT.with_borrow(|policy| policy.repair) {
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
                agent: if client == Client::Media {
                    Agent::with_parts(
                        config,
                        DefaultConnector::default(),
                        MediaResolver::default(),
                    )
                } else {
                    Agent::new_with_config(config)
                },
            }
        };
        let agent = pool.agent.clone();
        pools.push_front(pool);
        agent
    })
}

#[cfg(test)]
pub(crate) fn metadata_agent() -> Agent {
    pooled(Client::Metadata)
}

pub(crate) fn metadata_get(url: &str) -> Result<Response<Body>, ureq::Error> {
    request_allowed()?;
    pooled(Client::Metadata).get(url).call()
}

pub(crate) fn metadata_head(url: &str) -> Result<Response<Body>, ureq::Error> {
    request_allowed()?;
    pooled(Client::Metadata)
        .head(url)
        .header("Accept-Encoding", "identity")
        .call()
}

// Bound API stalls separately from archive transfers. Retrying only the GET
// handshake handles sockets a provider closed while idle, without replaying POSTs.
pub(crate) fn catalog_get(
    mut get: impl FnMut() -> Result<Response<Body>, ureq::Error>,
) -> Result<Response<Body>, ureq::Error> {
    let start = Instant::now();
    let mut request = || {
        request_allowed()?;
        get()
    };
    match request() {
        Err(e) if transient(&e) && start.elapsed() < Duration::from_secs(15) => request(),
        result => result,
    }
}

pub(crate) fn request_allowed() -> Result<(), ureq::Error> {
    crate::operation::checkpoint().map_err(io::Error::other)?;
    refresh().map_err(io::Error::other)?;
    if crate::download::offline() {
        return Err(
            io::Error::other(crate::operation::fail("offline", "Downloads are offline")).into(),
        );
    }
    Ok(())
}

pub(crate) fn content_get(_agent: &Agent, url: &str) -> Result<Response<Body>, ureq::Error> {
    let request = || {
        pooled(Client::Content).get(url).header(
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
        request_allowed()?;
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
