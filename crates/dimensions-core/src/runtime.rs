use crate::{
    accounts, download, fabric, forge, java, jre,
    library::{self, Instance, Loader},
    manifest, microsoft, migration, neo, preferences, quilt,
};
use std::{
    env,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Metadata,
    Java,
    Libraries,
    Assets,
    Authorizing,
    Starting,
    Running(u32),
}
type Report<'a> = dyn Fn(Phase, usize, usize, u64, u64) + Sync + 'a;

fn message(e: io::Error) -> String {
    e.to_string()
}

fn directory(root: &Path, name: &str) -> Result<PathBuf, String> {
    let path = root.join(name);
    fs::create_dir_all(&path).map_err(message)?;
    if !path
        .symlink_metadata()
        .map_err(message)?
        .file_type()
        .is_dir()
    {
        return Err(format!("Not a private directory: {}", path.display()));
    }
    Ok(path)
}

pub fn instance(root: &Path, id: &str) -> Result<Instance, String> {
    let row = library::lookup(&root.join("instances"), id)?;
    if row.archived {
        return Err("Select an active instance.".into());
    }
    Ok(row)
}

pub fn game_dir(root: &Path, id: &str) -> Result<PathBuf, String> {
    if uuid::Uuid::try_parse(id).is_err() || id.len() != 36 {
        return Err("Invalid instance ID".into());
    }
    directory(&games_root(root)?, id)
}

pub fn games_root(root: &Path) -> Result<PathBuf, String> {
    let configured = preferences::load(root)?.games;
    if configured.is_empty() {
        return directory(root, "games");
    }
    let path = PathBuf::from(configured);
    if !path.symlink_metadata().map_err(message)?.is_dir() {
        return Err("Game directory unavailable".into());
    }
    Ok(path)
}

pub fn instance_lock(root: &Path, id: &str) -> Result<File, String> {
    instance(root, id)?;
    let game = game_dir(root, id)?;
    let guard = lock(&game)?;
    #[cfg(windows)]
    if windows::busy(&game).map_err(message)? {
        return Err("Instance is running".into());
    }
    Ok(guard)
}

pub fn lock(root: &Path) -> Result<File, String> {
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("runtime.lock"))
        .map_err(message)?;
    lock.try_lock()
        .map_err(|_| "A game or installation is already active".to_string())?;
    Ok(lock)
}

struct Installation {
    java: PathBuf,
    libraries: Vec<PathBuf>,
    natives: Vec<download::Artifact>,
    major: u32,
    index: String,
    kind: String,
}

fn libraries(
    cache: &Path,
    row: &Instance,
    vanilla: Vec<download::Artifact>,
) -> Result<Vec<download::Artifact>, String> {
    let mut overlay = match &row.loader {
        Loader::Vanilla | Loader::NeoForge(_) | Loader::Forge(_) => return Ok(vanilla),
        Loader::Fabric(version) => fabric::resolve(cache, &row.version, version)?,
        Loader::Quilt(version) => quilt::resolve(cache, &row.version, version)?,
    };
    overlay.extend(vanilla);
    Ok(overlay)
}

fn install(
    cache: &Path,
    row: &Instance,
    mirror: bool,
    cancel: &AtomicBool,
    report: &Report<'_>,
) -> Result<Installation, String> {
    report(Phase::Metadata, 0, 0, 0, 0);
    let read = |file: download::Artifact| {
        download::fetch_game(
            cache,
            std::slice::from_ref(&file),
            cancel,
            &|_, _, _, _| {},
            mirror,
        )?;
        fs::read(cache.join(file.path)).map_err(message)
    };
    let neo = neo::supported(row)?;
    let forge = forge::supported(row)?;
    let release = manifest::resolve_for_launch(cache, &row.version, mirror)?;
    let (index, vanilla, natives) =
        manifest::parse_for_launch(&row.version, &read(release.artifact)?)?;
    let assets = manifest::assets(&read(index)?)?;
    if legacy_logging(&row.version, release.major) {
        // Mojang's legacy Log4j builds require the patched layout; the later
        // formatMsgNoLookups system property alone is ineffective here.
        let file = download::Artifact {
            path: "assets/log_configs/client-1.12.xml".into(),
            url: "https://piston-data.mojang.com/v1/objects/bd65e7d2e3c237be76cfbef4c2405033d7f91521/client-1.12.xml".into(),
            size: 888,
            sha1: "bd65e7d2e3c237be76cfbef4c2405033d7f91521".into(),
        };
        download::fetch_game(cache, &[file], cancel, &|_, _, _, _| {}, mirror)?;
    }
    let libraries = libraries(cache, row, vanilla)?;
    report(Phase::Java, 0, 0, 0, 0);
    let config = preferences::load(cache.parent().ok_or("Invalid runtime directory")?)?;
    let java = if let Some(path) = row.java.configured(release.major, &config)? {
        path
    } else if let Ok(path) = java::discover(cache, release.major) {
        path
    } else {
        jre::provision(cache, release.major, cancel, &|n, t, bytes, left| {
            report(Phase::Java, n, t, bytes, left)
        })?
    };
    let fetch = |phase, files: &[download::Artifact]| {
        report(phase, 0, 0, 0, 0);
        download::fetch_game(
            cache,
            files,
            cancel,
            &|n, t, bytes, left| report(phase, n, t, bytes, left),
            mirror,
        )
    };
    fetch(Phase::Libraries, &libraries)?;
    if !natives.is_empty() {
        fetch(Phase::Libraries, &natives)?;
    }
    let libraries = if neo || forge {
        let patch = if neo { neo::install } else { forge::install };
        patch(
            row,
            cache,
            &java,
            &libraries,
            cancel,
            &|n, t, bytes, left| report(Phase::Libraries, n, t, bytes, left),
        )?
    } else {
        libraries.into_iter().map(|f| cache.join(f.path)).collect()
    };
    fetch(Phase::Assets, &assets)?;
    Ok(Installation {
        java,
        libraries,
        natives,
        major: release.major,
        index: release.index,
        kind: release.kind,
    })
}

fn legacy_logging(version: &str, major: u32) -> bool {
    major == 8 || matches!(version, "1.18" | "1.18.1")
}

fn virtual_mac() -> bool {
    cfg!(target_os = "macos")
        && Command::new("/usr/sbin/sysctl")
            .args(["-n", "kern.hv_vmm_present"])
            .output()
            .is_ok_and(|o| o.status.success() && o.stdout == b"1\n")
}

fn graphics(game: &Path, virtualized: bool) -> io::Result<()> {
    if virtualized {
        // 26.4.1 resets unversioned options on migration; the VM cannot render Vulkan.
        match File::create_new(game.join("options.txt")) {
            Ok(mut f) => f.write_all(b"version:5141\npreferredGraphicsBackend:\"opengl\"\n")?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn game_process(program: &Path, game: &Path, temp: &Path) -> Command {
    let mut cmd = Command::new(program);
    cmd.current_dir(game)
        .env("HOME", game)
        .env("TMPDIR", temp)
        .env_remove("JAVA_TOOL_OPTIONS")
        .env_remove("_JAVA_OPTIONS")
        .env_remove("JDK_JAVA_OPTIONS")
        .env_remove("DIMENSIONS_CURSEFORGE_API_KEY")
        .stdin(Stdio::piped());
    cmd
}

fn command(
    install: Installation,
    row: &Instance,
    game: &Path,
    cache: &Path,
    temp: &Path,
    profile: Option<(&str, &str)>,
    server: Option<&str>,
) -> Result<Command, String> {
    if !(1024..=32768).contains(&row.memory_mb) {
        return Err("Invalid memory limit".into());
    }
    row.launch.validate(row.memory_mb)?;
    let mut cmd = game_process(&install.java, game, temp);
    if cfg!(target_os = "macos") {
        cmd.arg("-XstartOnFirstThread");
    }
    cmd.arg(format!("-Xms{}m", row.launch.min_memory_mb))
        .arg(format!("-Xmx{}M", row.memory_mb));
    cmd.args(&row.java.args);
    if !install.natives.is_empty() {
        let mut property = std::ffi::OsString::from("-Djava.library.path=");
        property.push(temp.join("natives"));
        cmd.arg(property);
    }
    if legacy_logging(&row.version, install.major) {
        let mut property = std::ffi::OsString::from("-Dlog4j.configurationFile=");
        property.push(cache.join("assets/log_configs/client-1.12.xml"));
        cmd.arg(property);
    }
    if install.major == 25 {
        cmd.args([
            "--enable-native-access=ALL-UNNAMED",
            "-XX:StackShadowPages=32",
            "--add-exports",
            "java.base/jdk.internal.misc=ALL-UNNAMED",
        ]);
    }
    let main = if neo::supported(row)? {
        let mut library_directory = std::ffi::OsString::from("-DlibraryDirectory=");
        library_directory.push(cache.join("libraries"));
        cmd.arg("-Djava.net.preferIPv6Addresses=system")
            .arg(library_directory)
            .args([
                "--add-opens",
                "java.base/java.lang.invoke=ALL-UNNAMED",
                "--add-exports",
                "jdk.naming.dns/com.sun.jndi.dns=java.naming",
            ]);
        "net.neoforged.fml.startup.Client"
    } else if forge::supported(row)? {
        forge::jvm(&mut cmd, row, cache, &install.libraries)?;
        forge::MAIN
    } else if matches!(row.loader, Loader::Quilt(_)) {
        quilt::MAIN
    } else if row.loader.supported_fabric()? {
        if install.major >= 21 {
            cmd.args(["-XX:+UnlockDiagnosticVMOptions", "-XX:-UseBASE64Intrinsics"]);
        }
        cmd.arg("-DFabricMcEmu= net.minecraft.client.main.Main ");
        "net.fabricmc.loader.impl.launch.knot.KnotClient"
    } else {
        "net.minecraft.client.main.Main"
    };
    for (key, path) in [("user.home", game), ("java.io.tmpdir", temp)] {
        let mut property = std::ffi::OsString::from(format!("-D{key}="));
        property.push(path);
        cmd.arg(property);
    }
    let classpath = env::join_paths(
        std::iter::once(temp).chain(install.libraries.iter().map(PathBuf::as_path)),
    )
    .map_err(|_| "Invalid Java classpath separator in data directory".to_string())?;
    cmd.arg("-cp").arg(classpath);
    if cfg!(windows) || profile.is_some() {
        cmd.arg("AuthenticatedLaunch");
    }
    if cfg!(windows) {
        cmd.arg("--wait-for-launcher");
    }
    if let Some((name, id)) = profile {
        cmd.args([main, "--username", name, "--uuid", id]);
        if install.major == 8 {
            cmd.args(["--userType", "mojang"]);
        } else {
            cmd.args(["--clientId", microsoft::CLIENT_ID, "--userType", "msa"]);
        }
    } else {
        if !cfg!(windows) {
            cmd.stdin(Stdio::null());
        }
        cmd.args([main, "--demo", "--username", "Player", "--accessToken", "0"]);
    }
    if let Some(server) = server {
        join::arguments(&mut cmd, &row.version, server);
    }
    cmd.args([
        "--version",
        &row.version,
        "--versionType",
        &install.kind,
        "--gameDir",
    ])
    .arg(game)
    .arg("--assetsDir")
    .arg(cache.join("assets"))
    .args(["--assetIndex", &install.index, "--width"])
    .arg(row.launch.width.to_string())
    .arg("--height")
    .arg(row.launch.height.to_string());
    if row.launch.fullscreen {
        cmd.arg("--fullscreen");
    }
    forge::game_args(&mut cmd, row)?;
    if let Loader::NeoForge(version) = &row.loader {
        cmd.args([
            "--fml.neoForgeVersion",
            version,
            "--fml.mcVersion",
            &row.version,
            "--fml.neoFormVersion",
            "1",
        ]);
    }
    Ok(cmd)
}

fn startup_log(game: &Path) -> Result<Vec<u8>, String> {
    let mut file = File::open(game.join("launcher.log")).map_err(message)?;
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(4 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(message)?;
    Ok(bytes)
}

fn rendered(log: &str) -> bool {
    log.lines().any(|line| {
        line.contains("[Render thread/INFO]: Created: ")
            && line.contains("minecraft:textures/atlas/gui.png-atlas")
    })
}

fn check_exit(game: &Path, status: ExitStatus) -> Result<bool, String> {
    let bytes = startup_log(game)?;
    let log = String::from_utf8_lossy(&bytes);
    if log.contains("GLFW error 65545: NSGL: Failed to find a suitable pixel format") {
        return Err("Minecraft could not create an accelerated OpenGL window. Try a Mac with hardware OpenGL support.".into());
    }
    if !status.success() {
        if let Ok(tail) = read_tail(game)
            && let Some(reason) = crate::diagnostics::diagnose(&tail)
        {
            return Err(reason.into());
        }
        return Err(format!(
            "Minecraft exited with {status}. Check the session log."
        ));
    }

    // Minecraft can catch a startup failure and return normally. Missing UI evidence
    // alone isn't a failure: the player may have closed the window during startup.
    if rendered(&log) {
        let tail = read_tail(game)?;
        if [
            "---- Minecraft Crash Report ----",
            "#@!@# Game crashed!",
            "Encountered an unexpected exception",
            "Exception in thread \"main\"",
        ]
        .iter()
        .any(|msg| log.contains(msg) || tail.contains(msg))
        {
            return Err("Minecraft crashed after startup. Check the session log.".into());
        }
        return Ok(true);
    }
    if let Some(reason) = crate::diagnostics::diagnose(&log) {
        return Err(reason.into());
    }
    if [
        "---- Minecraft Crash Report ----",
        "#@!@# Game crashed!",
        "Exception in thread \"main\"",
        "Uncaught exception in thread \"main\"",
        "Encountered an unexpected exception",
        "Failed to start Minecraft",
        "Failed to create window",
        "Failed to initialize graphics",
    ]
    .iter()
    .any(|marker| log.contains(marker))
    {
        return Err("Minecraft failed to start. Check the session log.".into());
    }
    Ok(false)
}

fn read_tail(game: &Path) -> Result<String, String> {
    let path = game.join("launcher.log");
    if !path.symlink_metadata().map_err(message)?.is_file() {
        return Err("Invalid log file".into());
    }
    let mut f = File::open(path).map_err(message)?;
    let start = f.metadata().map_err(message)?.len().saturating_sub(65537);
    f.seek(SeekFrom::Start(start)).map_err(message)?;
    let mut bytes = Vec::new();
    f.take(65537).read_to_end(&mut bytes).map_err(message)?;
    // Never expose a partial first record: its credential label may be outside the tail.
    let offset = if start == 0 && bytes.len() <= 65536 {
        0
    } else {
        bytes
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |i| i + 1)
    };
    Ok(String::from_utf8_lossy(&bytes[offset..]).into_owned())
}

#[derive(Default)]
pub struct LogReport {
    pub text: String,
    pub line: Option<usize>,
    pub advice: Option<&'static str>,
    pub diagnostic_code: Option<&'static str>,
}

pub fn log_report(game: &Path) -> Result<LogReport, String> {
    use crate::diagnostics::{analyze, redact};
    let log = read_tail(game)?;
    let (line, failure) = analyze(&log);
    Ok(LogReport {
        text: redact(log.trim_end_matches(['\r', '\n'])),
        line,
        advice: failure.advice(),
        diagnostic_code: failure.code(),
    })
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::check_storage;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod reconnect;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub use reconnect::{awaiting_exit, sessions};

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn awaiting_exit(_: &Path, _: &str) -> bool {
    false
}

pub struct LiveGame {
    pub id: String,
    pub pid: u32,
    pub started: i64,
    pub demo: bool,
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
pub fn sessions(_: &Path) -> Result<Vec<LiveGame>, String> {
    Ok(Vec::new())
}

pub enum Launch<'a> {
    Verify,
    Demo,
    Profile(&'a str),
    Local(&'a str),
    Offline(&'a str),
}

impl<'a> Launch<'a> {
    pub fn account(id: &'a str) -> Self {
        if accounts::is_local(id) {
            Self::Local(id)
        } else {
            Self::Profile(id)
        }
    }
}

mod join;
pub(crate) fn supports_quick_play(version: &str) -> bool {
    !version
        .strip_prefix("1.")
        .and_then(|v| v.split('.').next()?.parse::<u32>().ok())
        .is_some_and(|minor| minor < 20)
}
mod quick_play;
pub use quick_play::{RecentPlay, recent_play};

pub(super) fn valid_server_address(address: &str) -> bool {
    join::valid(address)
}

fn validate_launch(
    mode: &Launch<'_>,
    development: bool,
    server: Option<&str>,
) -> Result<(), String> {
    if let Some(server) = server {
        if development || matches!(mode, Launch::Verify | Launch::Demo) {
            return Err("Cannot join a server in this launch mode.".into());
        }
        if !join::valid(server) {
            return Err("Invalid server address.".into());
        }
    }
    if development && !matches!(mode, Launch::Demo | Launch::Offline(_)) {
        return Err("Development instances require offline or demo mode.".into());
    }
    Ok(())
}

// An ordinary world needs the owner's original UUID. Only isolated local
// clients use the persistent identity of their temporary instance instead.
fn local_player(selected: accounts::Profile, player: Option<&str>) -> accounts::Profile {
    match player {
        Some(name) => accounts::Profile {
            name: name.to_owned(),
            id: accounts::local_uuid(name),
        },
        None => selected,
    }
}

fn record_played(root: &Path, id: &str, development: bool) -> Result<(), String> {
    if development {
        return Ok(());
    }
    library::played(&root.join("instances"), id)
}

pub(crate) mod world_lease;

#[cfg(unix)]
fn inherit_locks(
    cmd: &mut Command,
    descriptors: impl AsRef<[std::os::fd::RawFd]> + Send + Sync + 'static,
) {
    use std::os::unix::process::CommandExt;
    // Only the forked child clears CLOEXEC. The caller holds every file through
    // spawn; fcntl is async-signal-safe and the descriptor list is built before fork.
    unsafe {
        cmd.pre_exec(move || {
            for &fd in descriptors.as_ref() {
                if libc::fcntl(fd, libc::F_SETFD, 0) == -1 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
}

#[cfg(unix)]
fn spawn_locked(
    cmd: &mut Command,
    root: &Path,
    instance: &File,
) -> io::Result<std::process::Child> {
    use std::os::fd::AsRawFd;
    let storage = File::options()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(root.join("storage.lock"))?;
    storage.try_lock_shared()?;
    inherit_locks(cmd, [instance.as_raw_fd(), storage.as_raw_fd()]);
    cmd.spawn()
}

pub struct Destination<'a> {
    pub server: Option<&'a str>,
    pub world_id: Option<&'a str>,
}

struct Session {
    // Fields drop in order: retire the registration before reconnect or a
    // subsequent launch can acquire the instance lock, including on errors.
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    _registration: Option<reconnect::Registration>,
    _instance: File,
}

pub fn run(
    root: &Path,
    id: &str,
    mode: Launch<'_>,
    mirror: bool,
    cancel: &AtomicBool,
    report: &Report<'_>,
    target: Destination<'_>,
) -> Result<(), String> {
    let instance_guard = instance_lock(root, id)?;
    let preparation = lock(root)?;
    let row = instance(root, id)?;
    let development = migration::development(root, &row)?;
    let Destination { server, world_id } = target;
    if world_id.is_some()
        && (server.is_some()
            || development.is_some()
            || matches!(mode, Launch::Demo | Launch::Verify))
    {
        return Err("Choose a saved world and a regular account without a server".into());
    }
    let regular = development.is_none() && !matches!(mode, Launch::Demo | Launch::Verify);
    validate_launch(&mode, development.is_some(), server)?;
    let cache = directory(root, "runtime")?;
    let installed = crate::network::with_settings(root, || {
        download::cache_only(matches!(mode, Launch::Offline(_)), || {
            install(&cache, &row, mirror, cancel, report)
        })
    })?;
    let game = game_dir(root, id)?;
    let temp = tempfile::tempdir_in(&game).map_err(message)?;
    if !installed.natives.is_empty() {
        manifest::extract_natives(&cache, &installed.natives, &temp.path().join("natives"))?;
    }
    let identity = match mode {
        Launch::Verify => return Ok(()),
        Launch::Demo => None,
        Launch::Local(account) | Launch::Offline(account) => {
            let profile = local_player(
                accounts::offline(root, account)?,
                development.as_ref().map(|(name, _)| name.as_str()),
            );
            // The Java wrapper requires a nonempty argument. Never pass a
            // Microsoft credential to a client running in offline mode.
            Some((profile, "0".to_owned()))
        }
        Launch::Profile(account) => {
            report(Phase::Authorizing, 0, 0, 0, 0);
            if cancel.load(Ordering::Acquire) {
                return Err("Cancelled".into());
            }
            let microsoft::Identity { id, name, token } = accounts::authorize(root, account)?;
            Some((accounts::Profile { id, name }, token))
        }
    };
    report(Phase::Starting, 0, 0, 0, 0);
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    if cfg!(windows) || identity.is_some() {
        fs::write(
            temp.path().join("AuthenticatedLaunch.class"),
            include_bytes!(concat!(env!("OUT_DIR"), "/AuthenticatedLaunch.class")),
        )
        .map_err(message)?;
    }
    graphics(&game, row.version == "26.4.1" && virtual_mac()).map_err(message)?;
    let log_path = game.join("launcher.log");
    let log = tempfile::NamedTempFile::new_in(&game)
        .map_err(message)?
        .persist(&log_path)
        .map_err(|e| e.to_string())?;
    let mut cmd = command(
        installed,
        &row,
        &game,
        &cache,
        temp.path(),
        identity
            .as_ref()
            .map(|(p, _)| (p.name.as_str(), p.id.as_str())),
        development
            .as_ref()
            .and_then(|(_, server)| server.as_deref())
            .or(server),
    )?;
    cmd.stdout(log.try_clone().map_err(message)?).stderr(log);
    // Even a server launch can return to the single-player menu.
    let worlds = if development.is_none() {
        world_lease::for_game(&game).map_err(|e| format!("Cannot secure saved worlds: {e}"))?
    } else {
        Vec::new()
    };
    let evidence = if regular {
        quick_play::prepare(&mut cmd, root, &row, &game, temp.path(), world_id)?
    } else {
        None
    };
    #[cfg(unix)]
    let spawned = world_lease::spawn(cmd, root, &instance_guard, &worlds);
    #[cfg(not(unix))]
    let spawned = cmd.spawn();
    let mut child = spawned.map_err(|e| format!("Could not start Java: {e}"))?;
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let registration = reconnect::register(root, id, child.id(), identity.is_none());
    #[cfg(windows)]
    let registration =
        match windows::handoff(root, &game, id, &mut child, identity.is_none(), &worlds) {
            Ok(record) => Some(record),
            Err(error) => {
                drop(child.stdin.take());
                let _ = child.wait();
                return Err(format!("Could not transfer game locks: {error}"));
            }
        };
    let session = Session {
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        _registration: registration,
        _instance: instance_guard,
    };
    let sent = identity.map(|(_, token)| child.stdin.take().unwrap().write_all(token.as_bytes()));
    if matches!(sent, Some(Err(_))) {
        let _ = child.wait();
        return Err("Could not deliver Minecraft credentials.".into());
    }
    drop(preparation);
    report(Phase::Running(child.id()), 0, 0, 0, 0);
    let status = child.wait().map_err(message)?;
    if check_exit(&game, status)? && regular && !cancel.load(Ordering::Acquire) {
        let target = evidence
            .as_deref()
            .and_then(|file| quick_play::confirmed(root, &row, file));
        drop(worlds);
        quick_play::settle(root, id, target, session)?;
    }
    Ok(())
}

#[cfg(all(test, unix))]
fn in_lock_test_child() -> bool {
    // pre_exec forces fork, which holds parallel tests' lock descriptors until
    // exec even with CLOEXEC. Run each spawn_locked test alone in a fresh process.
    const CHILD: &str = "DIMENSIONS_LOCK_TEST";
    let thread = std::thread::current();
    let name = thread.name().unwrap();
    if env::var(CHILD).as_deref() == Ok(name) {
        return true;
    }
    let output = Command::new(env::current_exe().unwrap())
        .args(["--exact", name])
        .env(CHILD, name)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(
        output.status.success() && stdout.contains(name),
        "{stdout}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_instance(root: &Path) -> String {
        library::create(
            &root.join("instances"),
            "Game".into(),
            "26.3".into(),
            crate::library::Loader::Vanilla,
        )
        .unwrap()
        .id
    }

    #[test]
    fn direct_access_is_independent_of_unrelated_corrupt_records() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = create_instance(root);
        let bad = create_instance(root);
        fs::write(root.join("instances").join(format!("{bad}.json")), b"{").unwrap();
        assert_eq!(instance(root, &id).unwrap().id, id);
        assert!(instance(root, &bad).is_err());
    }

    #[test]
    fn separate_instances_can_run_but_not_twice() {
        let root = tempfile::tempdir().unwrap();
        let first = create_instance(root.path());
        let second = create_instance(root.path());
        let guard = instance_lock(root.path(), &first).unwrap();
        assert!(instance_lock(root.path(), &first).is_err());
        assert!(instance_lock(root.path(), &second).is_ok());
        drop(guard);
        assert!(instance_lock(root.path(), &first).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn concurrent_children_have_private_game_directories_and_locks() {
        if !in_lock_test_child() {
            return;
        }
        let root = tempfile::tempdir().unwrap();
        let start = || {
            let id = create_instance(root.path());
            let lock = instance_lock(root.path(), &id).unwrap();
            let game = game_dir(root.path(), &id).unwrap();
            let temp = directory(&game, "tmp").unwrap();
            // Signal readiness only after writing in the child's cwd, then block until
            // Child::wait closes its stdin. No timing assumptions about either process.
            let mut cmd = game_process(Path::new("/bin/sh"), &game, &temp);
            cmd.args([
                "-ec",
                r#"
                    test "$HOME" -ef .
                    test "$TMPDIR" -ef tmp
                    echo $$ > child.pid
                    printf .
                    read -r line || :
                    "#,
            ])
            .stdout(Stdio::piped());
            let mut child = spawn_locked(&mut cmd, root.path(), &lock).unwrap();
            child.stdout.take().unwrap().read_exact(&mut [0]).unwrap();
            (id, lock, game, child)
        };
        let (first, first_lock, a, mut one) = start();
        let (second, _second_lock, b, mut two) = start();
        assert_ne!(one.id(), two.id());
        drop((first_lock, _second_lock));
        let storage = File::open(root.path().join("storage.lock")).unwrap();
        assert!(storage.try_lock().is_err());
        for (id, game, child) in [(&first, a, &mut one), (&second, b, &mut two)] {
            assert!(child.try_wait().unwrap().is_none());
            assert!(instance_lock(root.path(), id).is_err());
            let pid = fs::read_to_string(game.join("child.pid")).unwrap();
            assert_eq!(pid.trim(), child.id().to_string());
        }
        assert!(one.wait().unwrap().success());
        assert!(instance_lock(root.path(), &first).is_ok());
        assert!(two.try_wait().unwrap().is_none());
        assert!(instance_lock(root.path(), &second).is_err());
        assert!(two.wait().unwrap().success());
        assert!(storage.try_lock().is_ok());
    }

    #[test]
    fn vm_defaults_are_non_destructive() {
        let game = tempfile::tempdir().unwrap();
        let options = game.path().join("options.txt");
        graphics(game.path(), false).unwrap();
        assert!(!options.exists());
        graphics(game.path(), true).unwrap();
        assert!(fs::read_to_string(&options).unwrap().contains("opengl"));
        fs::write(&options, "custom").unwrap();
        graphics(game.path(), true).unwrap();
        assert_eq!(fs::read_to_string(options).unwrap(), "custom");
    }

    fn installation(major: u32, kind: &str, index: &str) -> Installation {
        Installation {
            java: "java".into(),
            libraries: vec![],
            natives: vec![],
            major,
            kind: kind.into(),
            index: index.into(),
        }
    }

    #[test]
    fn offline_pins_require_verified_metadata_and_keep_loader_overlays_first() {
        let root = tempfile::tempdir().unwrap();
        let cache = root.path().join("runtime");
        let mut row = instance(root.path(), &create_instance(root.path())).unwrap();
        download::cache_only(true, || {
            for game in ["1.21.11", "26.3", "26.4.1"] {
                row.version = game.into();
                row.loader = Loader::Fabric(library::FABRIC_VERSION.into());
                let error = install(
                    &cache,
                    &row,
                    false,
                    &AtomicBool::new(false),
                    &|_, _, _, _, _| {},
                )
                .err()
                .unwrap();
                assert!(
                    error.contains(&format!("{game}.json")) && error.contains("verify"),
                    "{error}"
                );
                let file = manifest::resolve(&cache, game).unwrap().artifact;
                let files = libraries(&cache, &row, vec![file]).unwrap();
                assert!(files.last().unwrap().path.ends_with(format!("{game}.json")));
                assert!(
                    files
                        .iter()
                        .any(|f| f.path.ends_with("fabric-loader-0.20.1.jar"))
                );
                row.loader = Loader::Fabric("0.19.0".into());
                assert!(
                    libraries(&cache, &row, vec![])
                        .unwrap_err()
                        .contains("0.19.0")
                );
            }
            row.loader = Loader::Quilt(quilt::VERSION.into());
            let files = libraries(&cache, &row, vec![]).unwrap();
            assert!(
                files
                    .iter()
                    .any(|f| f.path.ends_with("quilt-loader-0.30.2.jar"))
            );
            row.loader = Loader::Quilt("0.30.1".into());
            assert!(
                libraries(&cache, &row, vec![])
                    .unwrap_err()
                    .contains("0.30.1")
            );
        });
    }

    #[test]
    fn launch_options_apply_to_the_next_session_and_never_exceed_its_budget() {
        #[cfg(unix)]
        if !in_lock_test_child() {
            return;
        }
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = create_instance(root);
        let current = instance(root, &id).unwrap();
        let settings = library::LaunchSettings {
            width: 1440,
            height: 900,
            fullscreen: true,
            min_memory_mb: 1536,
        };
        let guard = instance_lock(root, &id).unwrap();
        library::save_launch(root, &id, settings).unwrap();
        drop(guard);
        let args = |row: &Instance| {
            command(
                installation(25, "release", "34"),
                row,
                root,
                root,
                root,
                None,
                None,
            )
            .unwrap()
            .get_args()
            .map(|a| a.to_str().unwrap().to_owned())
            .collect::<Vec<_>>()
        };
        assert!(!args(&current).iter().any(|s| s == "--fullscreen"));
        let next = instance(root, &id).unwrap();
        let launched = args(&next);
        assert!(launched.windows(2).any(|s| s == ["-Xms1536m", "-Xmx2048M"]));
        assert!(
            launched
                .windows(5)
                .any(|s| s == ["--width", "1440", "--height", "900", "--fullscreen"])
        );
        for invalid in [
            library::LaunchSettings {
                width: 0,
                ..settings
            },
            library::LaunchSettings {
                height: 16385,
                ..settings
            },
            library::LaunchSettings {
                min_memory_mb: 2049,
                ..settings
            },
        ] {
            assert!(library::save_launch(root, &id, invalid).is_err());
        }
        let dir = root.join("instances");
        assert!(library::update(&dir, &id, "Less".into(), 1024, false, false).is_err());
        assert_eq!(instance(root, &id).unwrap(), next);
        assert_eq!(
            migration::duplicate(root, &id, "Copy".into())
                .unwrap()
                .launch,
            settings
        );
        for player in migration::develop(root, &id, 2, 1024, None).unwrap() {
            assert_eq!(player.launch.min_memory_mb, 1024);
            assert_eq!(player.launch.width, settings.width);
            assert!(library::save_launch(root, &player.id, settings).is_err());
        }
    }

    #[test]
    fn custom_jvm_options_are_separate_arguments_before_the_entry_point() {
        let root = tempfile::tempdir().unwrap();
        let mut row = instance(root.path(), &create_instance(root.path())).unwrap();
        row.java.args = vec!["-XX:+UseG1GC".into(), "-Dmod.name=A B".into()];
        let dir = root.path();
        let cmd = command(
            installation(25, "release", "34"),
            &row,
            dir,
            dir,
            dir,
            None,
            None,
        )
        .unwrap();
        let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
        let cp = args.iter().position(|&a| a == "-cp").unwrap();
        assert!(
            args[..cp]
                .windows(3)
                .any(|a| a == ["-Xmx2048M", "-XX:+UseG1GC", "-Dmod.name=A B"])
        );
    }

    #[test]
    fn legacy_clients_use_private_natives_and_the_patched_logging_layout() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        let mut row = instance(dir, &create_instance(dir)).unwrap();
        row.version = "1.16.5".into();
        let mut install = installation(8, "release", "1.16");
        let pin = download::cache_only(true, || manifest::resolve(dir, "26.3")).unwrap();
        install.natives.push(pin.artifact);
        let cmd = command(
            install,
            &row,
            dir,
            dir,
            dir,
            Some(("Player", "id")),
            Some("localhost:22222"),
        )
        .unwrap();
        let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
        let native = format!("-Djava.library.path={}", dir.join("natives").display());
        let logging = format!(
            "-Dlog4j.configurationFile={}",
            dir.join("assets/log_configs/client-1.12.xml").display()
        );
        assert!(args.contains(&native.as_str()) && args.contains(&logging.as_str()));
        assert!(
            args.windows(4)
                .any(|a| a == ["--server", "localhost", "--port", "22222"])
        );
        assert!(!args.contains(&"--clientId") && !args.contains(&"--accessToken"));
    }

    #[test]
    fn real_profiles_use_private_input_and_versioned_entry_points() {
        let root = tempfile::tempdir().unwrap();
        let game = Path::new("test game");
        let identity = microsoft::Identity {
            id: "1234567890abcdef1234567890abcdef".into(),
            name: "Player".into(),
            token: "must-not-leak".into(),
        };
        for (version, major, kind, index) in [
            ("1.21.11", 21, "release", "29"),
            ("26.3", 25, "release", "34"),
            ("26.4.1", 25, "release", "36"),
            ("24w14a", 21, "snapshot", "16"),
            ("26.1-snapshot-1", 25, "snapshot", "30"),
        ] {
            for fabric in [false, true] {
                let row = library::create(
                    root.path(),
                    "game".into(),
                    version.into(),
                    if fabric {
                        crate::library::Loader::Fabric("0.20.1".into())
                    } else {
                        crate::library::Loader::Vanilla
                    },
                )
                .unwrap();
                let installed = || Installation {
                    libraries: vec!["a b.jar".into()],
                    ..installation(major, kind, index)
                };
                let cmd = command(
                    installed(),
                    &row,
                    game,
                    Path::new("cache"),
                    Path::new("temp"),
                    Some((&identity.name, &identity.id)),
                    None,
                )
                .unwrap();
                let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
                assert!(!format!("{cmd:?}").contains(&identity.token));
                assert!(!args.contains(&"--demo"));
                assert!(!args.contains(&"--accessToken"));
                assert!(args.windows(2).any(|a| a == ["--gameDir", "test game"]));
                assert!(args.windows(2).any(|a| a == ["--assetIndex", index]));
                assert!(args.windows(2).any(|a| a == ["--versionType", kind]));
                let cp = args.iter().position(|&arg| arg == "-cp").unwrap();
                for flag in [
                    "--enable-native-access=ALL-UNNAMED",
                    "-XX:StackShadowPages=32",
                    "java.base/jdk.internal.misc=ALL-UNNAMED",
                ] {
                    assert_eq!(args[..cp].contains(&flag), major == 25, "{version}: {flag}");
                }
                assert_eq!(args[..cp].contains(&"-XX:-UseBASE64Intrinsics"), fabric);
                assert!(args.contains(&"AuthenticatedLaunch"));
                let demo = command(
                    installed(),
                    &row,
                    game,
                    Path::new("cache"),
                    Path::new("temp"),
                    None,
                    None,
                )
                .unwrap();
                let demo_args: Vec<_> = demo.get_args().map(|s| s.to_str().unwrap()).collect();
                assert!(demo_args.contains(&"--demo"));
                assert!(!demo_args.contains(&"--quickPlayMultiplayer"));
                assert!(
                    demo_args
                        .windows(2)
                        .any(|pair| pair == ["--username", "Player"])
                );
                assert_eq!(demo_args.contains(&"AuthenticatedLaunch"), cfg!(windows));
                assert_eq!(demo_args.contains(&"--wait-for-launcher"), cfg!(windows));
                assert_eq!(
                    demo_args.contains(&"net.fabricmc.loader.impl.launch.knot.KnotClient"),
                    fabric
                );
                assert_eq!(
                    args.contains(&"net.fabricmc.loader.impl.launch.knot.KnotClient"),
                    fabric
                );
            }
        }
    }

    #[test]
    fn selected_loaders_use_their_own_entry_points_and_exact_versions() {
        let root = tempfile::tempdir().unwrap();
        let mut row = instance(root.path(), &create_instance(root.path())).unwrap();
        row.loader = library::Loader::NeoForge("26.3.0.119".into());
        let cache = root.path().join("runtime cache");
        let temp = root.path().join("temp");
        let client = cache.join("patched client.jar");
        let launch = |row: &Instance, profile: Option<&microsoft::Identity>| {
            command(
                Installation {
                    libraries: vec![client.clone()],
                    ..installation(25, "release", "34")
                },
                row,
                root.path(),
                &cache,
                &temp,
                profile.map(|p| (p.name.as_str(), p.id.as_str())),
                None,
            )
        };
        let identity = microsoft::Identity {
            id: "1234567890abcdef1234567890abcdef".into(),
            name: "Player".into(),
            token: "must-not-leak".into(),
        };
        for profile in [None, Some(&identity)] {
            let cmd = launch(&row, profile).unwrap();
            let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
            let cp = args.iter().position(|&arg| arg == "-cp").unwrap();
            let directory = format!("-DlibraryDirectory={}", cache.join("libraries").display());
            assert!(args[..cp].windows(6).any(|a| a
                == [
                    "-Djava.net.preferIPv6Addresses=system",
                    &directory,
                    "--add-opens",
                    "java.base/java.lang.invoke=ALL-UNNAMED",
                    "--add-exports",
                    "jdk.naming.dns/com.sun.jndi.dns=java.naming",
                ]));
            assert_eq!(
                env::split_paths(args[cp + 1]).collect::<Vec<_>>(),
                [temp.clone(), client.clone()]
            );
            let mut entry = args[cp + 2..].iter().copied();
            if cfg!(windows) || profile.is_some() {
                assert_eq!(entry.next(), Some("AuthenticatedLaunch"));
            }
            if cfg!(windows) {
                assert_eq!(entry.next(), Some("--wait-for-launcher"));
            }
            assert_eq!(entry.next(), Some("net.neoforged.fml.startup.Client"));
            if profile.is_none() {
                assert_eq!(entry.next(), Some("--demo"));
                assert!(args.windows(2).any(|a| a == ["--accessToken", "0"]));
            } else {
                assert!(!args.contains(&"--demo"));
                assert!(!args.contains(&"--accessToken"));
                assert!(!format!("{cmd:?}").contains(&identity.token));
            }
            assert!(args.ends_with(&[
                "--fml.neoForgeVersion",
                "26.3.0.119",
                "--fml.mcVersion",
                "26.3",
                "--fml.neoFormVersion",
                "1",
            ]));
        }
        row.version = "26.4.1".into();
        assert!(launch(&row, None).is_err());
        for (game, loader) in [("26.3", "26.3.0.118"), ("26.4.1", "26.4.1.2-beta")] {
            row.version = game.into();
            row.loader = Loader::NeoForge(loader.into());
            let cmd = launch(&row, None).unwrap();
            let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
            assert!(args.ends_with(&[
                "--fml.neoForgeVersion",
                loader,
                "--fml.mcVersion",
                game,
                "--fml.neoFormVersion",
                "1"
            ]));
        }
        for loader in [quilt::VERSION, "0.30.1"] {
            row.loader = Loader::Quilt(loader.into());
            let cmd = launch(&row, None).unwrap();
            assert!(cmd.get_args().any(|arg| arg == quilt::MAIN));
            assert!(!cmd.get_args().any(|arg| arg == "--fml.neoForgeVersion"));
        }
    }
    #[test]
    fn offline_preserves_world_owner_and_isolates_development_players() {
        let root = tempfile::tempdir().unwrap();
        let owner = accounts::Profile {
            id: "1234567890abcdef1234567890abcdef".into(),
            name: "Owner".into(),
        };
        validate_launch(&Launch::Offline(&owner.id), true, None).unwrap();
        let mut ids = std::collections::HashSet::new();
        for slot in 1..=2 {
            let row = instance(root.path(), &create_instance(root.path())).unwrap();
            let normal = local_player(owner.clone(), None);
            assert_eq!((&normal.name, &normal.id), (&owner.name, &owner.id));
            let dev = format!("Dev{slot}");
            let server = (slot == 2).then_some("localhost:25565");
            let player = local_player(owner.clone(), Some(&dev));
            assert_ne!(player.id, owner.id);
            assert!(ids.insert(player.id.clone()));
            assert_eq!(player.id, local_player(owner.clone(), Some(&dev)).id);
            let cmd = command(
                installation(25, "release", "34"),
                &row,
                Path::new("game"),
                Path::new("cache"),
                Path::new("temp"),
                Some((&player.name, &player.id)),
                server,
            )
            .unwrap();
            let args: Vec<_> = cmd.get_args().map(|a| a.to_str().unwrap()).collect();
            assert!(!args.contains(&"--demo"));
            assert!(args.windows(2).any(|a| a == ["--username", &dev]));
            if let Some(server) = server {
                assert!(
                    args.windows(2)
                        .any(|a| a == ["--quickPlayMultiplayer", server])
                );
            } else {
                assert!(!args.contains(&"--quickPlayMultiplayer"));
            }
            assert!(!args.contains(&owner.name.as_str()));
            assert!(!args.contains(&owner.id.as_str()));
        }
    }

    #[test]
    fn server_override_requires_an_ordinary_player_launch() {
        let server = Some("play.example.org:25565");
        for mode in [
            Launch::Local("local"),
            Launch::Profile("account"),
            Launch::Offline("account"),
        ] {
            validate_launch(&mode, false, server).unwrap();
            assert!(validate_launch(&mode, false, Some("host:0")).is_err());
            assert!(validate_launch(&mode, true, server).is_err());
        }
        assert!(validate_launch(&Launch::Demo, true, server).is_err());
        assert!(validate_launch(&Launch::Demo, false, server).is_err());
        assert!(validate_launch(&Launch::Verify, false, server).is_err());
    }

    #[test]
    fn development_demo_joins_the_local_server() {
        assert!(validate_launch(&Launch::Profile("account"), true, None).is_err());
        assert!(validate_launch(&Launch::Verify, true, None).is_err());
        validate_launch(&Launch::Demo, true, None).unwrap();

        let root = tempfile::tempdir().unwrap();
        let id = create_instance(root.path());
        let row = instance(root.path(), &id).unwrap();
        let cmd = command(
            installation(25, "release", "34"),
            &row,
            Path::new("game"),
            Path::new("cache"),
            Path::new("temp"),
            None,
            Some("localhost:25566"),
        )
        .unwrap();
        let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
        assert!(args.contains(&"--demo"));
        assert!(args.windows(2).any(|a| a == ["--username", "Player"]));
        assert!(!args.contains(&"DevPlayer2"));
        assert!(args.windows(2).any(|a| a == ["--accessToken", "0"]));
        assert!(
            args.windows(2)
                .any(|a| a == ["--quickPlayMultiplayer", "localhost:25566"])
        );
        assert_eq!(args.contains(&"AuthenticatedLaunch"), cfg!(windows));
        assert_eq!(args.contains(&"--wait-for-launcher"), cfg!(windows));
    }

    #[test]
    fn development_sessions_leave_play_history_unchanged() {
        let root = tempfile::tempdir().unwrap();
        let root = root.path();
        let id = create_instance(root);
        record_played(root, &id, true).unwrap();
        assert_eq!(instance(root, &id).unwrap().last_played, 0);
        record_played(root, &id, false).unwrap();
        assert!(instance(root, &id).unwrap().last_played > 0);
    }

    #[test]
    fn report_omits_partial_credentials_and_locates_before_redaction() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(
            tmp.path().join("launcher.log"),
            format!(
                "Authorization: {}secret\nstart\nCaused by: OutOfMemoryError /Users/Player/data\n",
                "x".repeat(65536)
            ),
        )
        .unwrap();
        let report = log_report(tmp.path()).unwrap();
        assert_eq!(report.text, "start\n[redacted]");
        assert_eq!(report.line, Some(1));
        assert_eq!(report.diagnostic_code, Some("out_of_memory"));
        assert!(report.advice.unwrap().contains("memory"));
    }

    #[test]
    fn zero_exit_reports_startup_failures_but_not_quit_or_realms() {
        let game = tempfile::tempdir().unwrap();
        let exit = |log: &str| {
            fs::write(game.path().join("launcher.log"), log).unwrap();
            check_exit(game.path(), ExitStatus::default())
        };
        for (failure, advice) in [
            ("Incompatible mods found!", "Mod conflict"),
            ("java.lang.OutOfMemoryError: Java heap space", "memory"),
            ("Failed to initialize GLFW", "OpenGL"),
            ("---- Minecraft Crash Report ----", "failed to start"),
            ("Exception in thread \"main\"", "failed to start"),
        ] {
            let log = format!("Realms service error (401)\n{failure}");
            assert!(exit(&log).unwrap_err().contains(advice), "{failure}");
        }
        assert!(!exit("").unwrap());
        assert!(!exit("[Render thread/INFO]: Stopping!").unwrap());
        assert!(!exit("[IO-Worker-1/ERROR]: Realms service error (401)").unwrap());
        let normal_quit = concat!(
            "[Render thread/INFO]: Created: 1024x1024x0 minecraft:textures/atlas/gui.png-atlas\n",
            "[Render thread/WARN]: GLFW error 65539: Invalid key\n",
            "[IO-Worker-1/ERROR]: Realms service error (401)\n",
            "[Render thread/INFO]: Stopping!"
        );
        assert!(exit(normal_quit).unwrap());
        assert!(exit(&format!("{normal_quit}\n#@!@# Game crashed!")).is_err());
    }

    #[test]
    fn startup_and_log_filtering() {
        let tmp = tempfile::tempdir().unwrap();
        let file = tmp.path().join("launcher.log");
        fs::write(
            &file,
            "AccessToken: secret\nGLFW error 65545: NSGL: Failed to find a suitable pixel format",
        )
        .unwrap();
        let error = check_exit(tmp.path(), ExitStatus::default()).unwrap_err();
        assert!(error.contains("accelerated OpenGL"));
        assert!(!log_report(tmp.path()).unwrap().text.contains("secret"));
    }
}
