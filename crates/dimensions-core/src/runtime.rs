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

#[derive(Clone, PartialEq, Eq)]
pub enum Phase {
    Metadata,
    MissingFiles,
    Java,
    Libraries,
    Assets,
    Authorizing,
    Starting,
    Running(u32, String),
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
    library::branch::ensure_ready(root, &row)?;
    if row.archived || migration::legacy_player(root, &row)? {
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
    let guard = acquire_instance(root, id)?;
    projection::ensure_settled(&game_dir(root, id)?)?;
    Ok(guard)
}

fn acquire_instance(root: &Path, id: &str) -> Result<File, String> {
    instance(root, id)?;
    let game = game_dir(root, id)?;
    let guard = lock(&game)?;
    #[cfg(windows)]
    check_game_lease(&game)?;
    // All launch, snapshot and modification paths hold the exclusive instance
    // guard before touching the Mod journal. Read-only probes never recover it.
    crate::mod_queue::recover_locked(&game)?;
    crate::mods::recover(&game)?;
    Ok(guard)
}

#[cfg(windows)]
pub(crate) fn check_game_lease(game: &Path) -> Result<(), String> {
    if windows::busy(game).map_err(message)? {
        return Err("Instance is running".into());
    }
    Ok(())
}

pub fn mod_attempt(root: &Path, id: &str) -> Result<Option<String>, String> {
    instance(root, id)?;
    let game = game_dir(root, id)?;
    if !projection::active(&game)? {
        return Ok(None);
    }
    reconnect::projected_attempt(root, id, &game).map(Some)
}

pub fn import_mod(root: &Path, id: &str, attempt: Option<&str>, path: &Path) -> Result<(), String> {
    with_mod_owner(root, id, |game, current| {
        if current != attempt {
            return Err("The selected game session changed".into());
        }
        let target = crate::mods::Target::for_instance(&instance(root, id)?)?;
        let import = |dest: &Path| crate::mods::import(dest, path, target);
        if current.is_some() || crate::mod_queue::has_pending(game)? {
            crate::mod_queue::edit_checked(game, || recheck_owner(root, id, game, current), import)
        } else {
            import(game)
        }
    })
}

fn with_mod_owner<T>(
    root: &Path,
    id: &str,
    action: impl FnOnce(&Path, Option<&str>) -> Result<T, String>,
) -> Result<T, String> {
    let game = game_dir(root, id)?;
    if projection::active(&game)? {
        let attempt = reconnect::projected_attempt(root, id, &game)?;
        return action(&game, Some(&attempt));
    }
    let _guard = instance_lock(root, id)?;
    action(&game, None)
}

fn recheck_owner(root: &Path, id: &str, game: &Path, attempt: Option<&str>) -> Result<(), String> {
    if let Some(attempt) = attempt
        && reconnect::projected_attempt(root, id, game)? != attempt
    {
        return Err("The active game session changed".into());
    }
    Ok(())
}

pub fn resolve_mod_plan(
    root: &Path,
    id: &str,
    fingerprint: &str,
    decision: crate::mod_queue::Resolution,
) -> Result<(), String> {
    with_mod_owner(root, id, |game, attempt| {
        crate::mod_queue::resolve(game, fingerprint, decision, || {
            recheck_owner(root, id, game, attempt)
        })
        .map(drop)
    })
}

/// An unregistered or unconfirmed JVM never grants permission to modify either tree.
pub fn edit_mods<T>(
    root: &Path,
    id: &str,
    edit: impl FnOnce(&Path) -> Result<T, String>,
) -> Result<T, String> {
    with_mod_owner(root, id, |game, attempt| {
        if attempt.is_some() || crate::mod_queue::has_pending(game)? {
            crate::mod_queue::edit_checked(game, || recheck_owner(root, id, game, attempt), edit)
        } else {
            edit(game)
        }
    })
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
    let fetch = |phase: Phase, files: &[download::Artifact]| {
        report(phase.clone(), 0, 0, 0, 0);
        download::fetch_game(
            cache,
            files,
            cancel,
            &|n, t, bytes, left| report(phase.clone(), n, t, bytes, left),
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

#[cfg(test)]
fn command(
    install: Installation,
    row: &Instance,
    game: &Path,
    cache: &Path,
    temp: &Path,
    profile: Option<(&str, &str)>,
    server: Option<&str>,
) -> Result<Command, String> {
    command_with_navigation(
        install,
        row,
        LaunchPaths { game, cache, temp },
        profile,
        server,
        None,
    )
}

struct LaunchPaths<'a> {
    game: &'a Path,
    cache: &'a Path,
    temp: &'a Path,
}

fn command_with_navigation(
    install: Installation,
    row: &Instance,
    LaunchPaths { game, cache, temp }: LaunchPaths<'_>,
    profile: Option<(&str, &str)>,
    server: Option<&str>,
    navigation: Option<&Navigation>,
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
    if let Some(navigation) = navigation {
        apply_navigation(&mut cmd, game, navigation)?;
    }
    let classpath = env::join_paths(
        std::iter::once(temp).chain(install.libraries.iter().map(PathBuf::as_path)),
    )
    .map_err(|_| "Invalid Java classpath separator in data directory".to_string())?;
    cmd.arg("-cp").arg(classpath);
    cmd.args(["AuthenticatedLaunch", "--wait-for-launcher"]);
    if let Some((name, id)) = profile {
        cmd.args([main, "--username", name, "--uuid", id]);
        if install.major == 8 {
            cmd.args(["--userType", "mojang"]);
        } else {
            cmd.args(["--clientId", microsoft::CLIENT_ID, "--userType", "msa"]);
        }
    } else {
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

fn startup_log_path(path: &Path) -> Result<Vec<u8>, String> {
    let mut file = File::open(path).map_err(message)?;
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(4 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(message)?;
    Ok(bytes)
}

fn startup_log(game: &Path) -> Result<Vec<u8>, String> {
    startup_log_path(&game.join("launcher.log"))
}

fn rendered(log: &str) -> bool {
    log.lines().any(|line| {
        line.contains("[Render thread/INFO]: Created: ")
            && line.contains("minecraft:textures/atlas/gui.png-atlas")
    })
}

fn successful_log(path: &Path) -> Result<bool, String> {
    let log = String::from_utf8_lossy(&startup_log_path(path)?).into_owned();
    let tail = read_tail_path(path)?;
    let crashed = [
        "---- Minecraft Crash Report ----",
        "#@!@# Game crashed!",
        "Encountered an unexpected exception",
        "Exception in thread \"main\"",
    ]
    .iter()
    .any(|marker| log.contains(marker) || tail.contains(marker));
    Ok(rendered(&log)
        && !crashed
        && (log.contains("[Render thread/INFO]: Stopping!")
            || tail.contains("[Render thread/INFO]: Stopping!")))
}

fn successful_session(game: &Path) -> Result<bool, String> {
    successful_log(&game.join("launcher.log"))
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
        return successful_session(game);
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

fn read_tail_path(path: &Path) -> Result<String, String> {
    read_log_path(path, None)
}

fn read_log_path(path: &Path, history: Option<&mut String>) -> Result<String, String> {
    if !path.symlink_metadata().map_err(message)?.is_file() {
        return Err("Invalid log file".into());
    }
    let mut f = File::open(path).map_err(message)?;
    let start = f.metadata().map_err(message)?.len().saturating_sub(65537);
    f.seek(SeekFrom::Start(start)).map_err(message)?;
    let mut bytes = Vec::new();
    (&mut f)
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(message)?;
    // Never expose a partial first record: its credential label may be outside the tail.
    let offset = if start == 0 && bytes.len() <= 65536 {
        0
    } else {
        bytes
            .iter()
            .position(|b| *b == b'\n')
            .map_or(bytes.len(), |i| i + 1)
    };
    // Read older records only for an explicit full view. Use the same file handle
    // and the exact tail boundary so rotation cannot mix two launches.
    if let Some(prefix) = history.filter(|_| start != 0 || offset != 0) {
        use std::io::BufRead;
        f.rewind().map_err(message)?;
        let mut older = io::BufReader::new(f.take(start + offset as u64));
        let mut record = Vec::new();
        while older.read_until(b'\n', &mut record).map_err(message)? != 0 {
            prefix.push_str(&crate::diagnostics::redact(&String::from_utf8_lossy(
                &record,
            )));
            record.clear();
        }
        if older.into_inner().limit() != 0 {
            return Err("Log changed while reading".into());
        }
    }
    Ok(String::from_utf8_lossy(&bytes[offset..]).into_owned())
}

fn read_tail(game: &Path) -> Result<String, String> {
    read_tail_path(&game.join("launcher.log"))
}

#[derive(Default)]
pub struct LogReport {
    pub text: String,
    pub line: Option<usize>,
    pub advice: Option<&'static str>,
    pub diagnostic_code: Option<&'static str>,
}

pub fn log_report(game: &Path) -> Result<LogReport, String> {
    read_tail(game).map(analyze_tail)
}

/// Preserve the tail used by dependency repairs; only the viewer joins the prefix.
pub fn complete_log_report(game: &Path) -> Result<(String, LogReport), String> {
    let mut prefix = String::new();
    let tail = read_log_path(&game.join("launcher.log"), Some(&mut prefix))?;
    Ok((prefix, analyze_tail(tail)))
}

fn analyze_tail(log: String) -> LogReport {
    use crate::diagnostics::{analyze, redact};
    let (line, failure) = analyze(&log);
    LogReport {
        text: redact(log.trim_end_matches(['\r', '\n'])),
        line,
        advice: failure.advice(),
        diagnostic_code: failure.code(),
    }
}

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::check_storage;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod reconnect;
#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub use reconnect::{
    SessionOwnership, SessionProbe, SessionSettlement, probe_attempt, probe_unregistered,
    session_probes,
};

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
pub(crate) mod projection;
pub use projection::{ensure_settled as ensure_worlds_settled, recovery_directory, retained_files};
mod quick_play;

pub(super) fn valid_server_address(address: &str) -> bool {
    join::valid(address)
}

fn validate_launch(mode: &Launch<'_>, server: Option<&str>) -> Result<(), String> {
    if let Some(server) = server {
        if matches!(mode, Launch::Verify | Launch::Demo) {
            return Err("Cannot join a server in this launch mode.".into());
        }
        if !join::valid(server) {
            return Err("Invalid server address.".into());
        }
    }
    Ok(())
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

struct AttemptLog {
    file: tempfile::NamedTempFile,
    destination: PathBuf,
}

impl AttemptLog {
    fn new(game: &Path, attempt: &str) -> Result<Self, String> {
        let file = tempfile::Builder::new()
            .prefix(&format!(".launcher-{attempt}-"))
            .suffix(".log")
            .tempfile_in(game)
            .map_err(message)?;
        Ok(Self {
            file,
            destination: game.join("launcher.log"),
        })
    }

    fn path(&self) -> &Path {
        self.file.path()
    }

    fn output(&self) -> Result<File, String> {
        self.file.as_file().try_clone().map_err(message)
    }

    fn publish(self) -> Result<File, String> {
        self.file
            .persist(self.destination)
            .map_err(|error| error.to_string())
    }

    #[cfg(all(unix, test))]
    fn keep(self) -> Result<PathBuf, String> {
        self.file
            .keep()
            .map(|(_, path)| path)
            .map_err(|error| error.to_string())
    }
}

struct Session {
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    registration: reconnect::Registration,
    instance: File,
    worlds: Vec<File>,
    game: PathBuf,
}

#[derive(Default)]
pub struct InstallOptions {
    pub mirror: bool,
    pub repair: bool,
    pub navigation: Option<Navigation>,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Navigation {
    pub attempt: String,
    pub nonce: String,
    pub port: u16,
    pub resources: PathBuf,
}

const NAVIGATION_JARS: [&str; 5] = [
    "dimensions-t1-navigation-1.0.0.jar",
    "fabric-api-base-1.0.5+4ebb5c083e.jar",
    "fabric-screen-api-v1-3.1.7+4ebb5c083e.jar",
    "fabric-lifecycle-events-v1-2.6.15+4ebb5c083e.jar",
    "fabric-resource-loader-v1-1.0.11+41ac47f03e.jar",
];

fn enabled_fabric_mod_ids(game: &Path) -> std::collections::HashSet<String> {
    fs::read_dir(game.join("mods"))
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "jar")
        })
        .filter_map(|entry| File::open(entry.path()).ok())
        .filter_map(|file| zip::ZipArchive::new(file).ok())
        .filter_map(|mut archive| {
            let mut manifest = String::new();
            archive
                .by_name("fabric.mod.json")
                .ok()?
                .read_to_string(&mut manifest)
                .ok()?;
            serde_json::from_str::<serde_json::Value>(&manifest)
                .ok()?
                .get("id")?
                .as_str()
                .map(str::to_owned)
        })
        .collect()
}

fn navigation_mods(game: &Path, navigation: &Navigation) -> Result<Vec<PathBuf>, String> {
    let mods = navigation.resources.join("mods");
    let installed = enabled_fabric_mod_ids(game);
    let mut selected = Vec::new();
    if !installed.contains("dimensions-t1-navigation") {
        selected.push(mods.join(NAVIGATION_JARS[0]));
    }
    let modules = [
        "fabric-api-base",
        "fabric-screen-api-v1",
        "fabric-lifecycle-events-v1",
        "fabric-resource-loader-v1",
    ];
    for (name, id) in NAVIGATION_JARS[1..].iter().zip(modules) {
        if !installed.contains("fabric-api") && !installed.contains(id) {
            selected.push(mods.join(name));
        }
    }
    if !navigation.resources.join("libT1Activation.dylib").is_file()
        || NAVIGATION_JARS
            .iter()
            .any(|name| !mods.join(name).is_file())
    {
        return Err("Navigation resources unavailable".into());
    }
    Ok(selected)
}

pub fn game_navigation_compatible(row: &Instance) -> bool {
    game_navigation_compatible_on(row, macos_major_version)
}

fn game_navigation_compatible_on(
    row: &Instance,
    macos_major: impl FnOnce() -> Option<u32>,
) -> bool {
    row.version == "1.21.11"
        && matches!(&row.loader, Loader::Fabric(version) if version == "0.20.1")
        && macos_major().is_some_and(|major| major >= 14)
}

#[cfg(target_os = "macos")]
fn macos_major_version() -> Option<u32> {
    static VERSION: std::sync::LazyLock<Option<u32>> = std::sync::LazyLock::new(|| {
        Command::new("/usr/bin/sw_vers")
            .args(["-productVersion"])
            .output()
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .and_then(|version| version.split('.').next()?.trim().parse().ok())
    });
    *VERSION
}

#[cfg(not(target_os = "macos"))]
fn macos_major_version() -> Option<u32> {
    None
}

fn apply_navigation(cmd: &mut Command, game: &Path, navigation: &Navigation) -> Result<(), String> {
    let mods = navigation_mods(game, navigation)?;
    let paths = env::join_paths(mods).map_err(|_| "Invalid navigation resource path")?;
    for property in [
        format!("-Dt1.port={}", navigation.port),
        format!("-Dt1.attempt={}", navigation.attempt),
        format!("-Dt1.nonce={}", navigation.nonce),
        format!("-Dt1.hostPID={}", std::process::id()),
    ] {
        cmd.arg(property);
    }
    let mut activation = std::ffi::OsString::from("-Dt1.activation=");
    activation.push(navigation.resources.join("libT1Activation.dylib"));
    let mut add_mods = std::ffi::OsString::from("-Dfabric.addMods=");
    add_mods.push(paths);
    cmd.arg(activation).arg(add_mods);
    Ok(())
}

pub fn run(
    root: &Path,
    id: &str,
    mode: Launch<'_>,
    options: InstallOptions,
    cancel: &AtomicBool,
    report: &Report<'_>,
    target: Destination<'_>,
) -> Result<(), String> {
    let instance_guard = acquire_instance(root, id)?;

    // Startup recovery hooks run here while this instance is exclusively locked.
    let game = game_dir(root, id)?;
    #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
    reconnect::settle_before_launch(root, id, &game)?;
    projection::ensure_settled(&game)?;
    let attempt = uuid::Uuid::now_v7().to_string();
    let attempted_at = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_err(|e| e.to_string())?
        .as_millis() as u64;
    let preparation = lock(root)?;
    let row = instance(root, id)?;
    let regular = !matches!(mode, Launch::Demo | Launch::Verify);
    let navigation = options
        .navigation
        .as_ref()
        .filter(|_| regular && row.game_navigation && game_navigation_compatible(&row));
    let Destination { server, world_id } = target;
    if world_id.is_some() && (server.is_some() || matches!(mode, Launch::Demo | Launch::Verify)) {
        return Err("Choose a saved world and a regular account without a server".into());
    }
    validate_launch(&mode, server)?;
    let cache = directory(root, "runtime")?;
    let cache_only = matches!(mode, Launch::Offline(_)) && !options.repair;
    let installation = crate::network::with_installation_policy(root, options.repair, || {
        download::cache_only(cache_only, || {
            install(&cache, &row, options.mirror, cancel, report)
        })
    });
    let installed = match installation {
        Err(_) if crate::operation::failure_category() == Some("missing_files") => {
            report(Phase::MissingFiles, 0, 0, 0, 0);
            return Ok(());
        }
        other => other?,
    };
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    let identity = match mode {
        Launch::Verify => return Ok(()),
        Launch::Demo => None,
        Launch::Local(account) | Launch::Offline(account) => {
            let profile = accounts::offline(root, account)?;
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
    if let Some(pending) = crate::mod_queue::preview(&game)? {
        if pending.conflicted {
            return Err("Review conflicting pending Mods before launching".into());
        }
        crate::mod_queue::apply_locked(&game, &pending.fingerprint)?;
    }
    let run = projection::prepare(root, &game, &row, &attempt)?;
    if !installed.natives.is_empty() {
        manifest::extract_natives(&cache, &installed.natives, &run.temp.join("natives"))?;
    }
    fs::write(
        run.temp.join("AuthenticatedLaunch.class"),
        include_bytes!(concat!(env!("OUT_DIR"), "/AuthenticatedLaunch.class")),
    )
    .map_err(message)?;
    graphics(&run.view, row.version == "26.4.1" && virtual_mac()).map_err(message)?;
    let log = AttemptLog::new(&game, &attempt)?;
    let candidate_log = log.path().to_owned();
    let mut cmd = command_with_navigation(
        installed,
        &row,
        LaunchPaths {
            game: &run.view,
            cache: &cache,
            temp: &run.temp,
        },
        identity
            .as_ref()
            .map(|(p, _)| (p.name.as_str(), p.id.as_str())),
        server,
        navigation,
    )?;
    cmd.stdout(log.output()?).stderr(log.output()?);
    if regular {
        quick_play::prepare(&mut cmd, root, &row, &run.view, &run.temp, world_id)?;
    }
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    #[cfg(unix)]
    let spawned = world_lease::spawn(cmd, root, &instance_guard, &run.leases);
    #[cfg(not(unix))]
    let spawned = cmd.spawn();
    let mut child = spawned.map_err(|e| format!("Could not start Java: {e}"))?;
    let registration_request = reconnect::Attempt {
        id,
        attempt: &attempt,
        attempted_at,
        demo: identity.is_none(),
        promote: regular,
        log: &candidate_log,
    };
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    let registration = match reconnect::register(root, registration_request, child.id()) {
        Ok(record) => record,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!("Could not register game: {error}"));
        }
    };
    #[cfg(windows)]
    let registration =
        match windows::handoff(root, &game, registration_request, &mut child, &run.leases) {
            Ok(record) => record,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Could not transfer game locks: {error}"));
            }
        };
    let published_log = match log.publish() {
        Ok(file) => file,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            registration.abort();
            return Err(error.to_string());
        }
    };
    drop(published_log);
    let worlds = match run.arm() {
        Ok(leases) => leases,
        Err(error) => {
            let _ = child.kill();
            let _ = child.wait();
            #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
            registration.abort();
            return Err(error);
        }
    };
    // The wrapper cannot invoke any game main (including demo) before this byte.
    let sent = child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("No game input"))
        .and_then(|mut input| {
            input.write_all(&[1])?;
            if let Some((_, token)) = identity {
                input.write_all(token.as_bytes())?;
            }
            Ok(())
        });
    if sent.is_err() {
        let _ = child.kill();
        let _ = child.wait();
        return Err("Could not deliver Minecraft credentials.".into());
    }
    let session = Session {
        #[cfg(any(windows, target_os = "linux", target_os = "macos"))]
        registration,
        instance: instance_guard,
        worlds,
        game: game.clone(),
    };
    drop(preparation);
    report(Phase::Running(child.id(), attempt), 0, 0, 0, 0);
    let status = child.wait().map_err(message)?;
    let result = check_exit(&game, status);
    let promote = matches!(result, Ok(true)) && regular && !cancel.load(Ordering::Acquire);
    quick_play::settle(root, id, None, session, promote)?;
    result.map(|_| ())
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

    fn navigation(root: &Path) -> Navigation {
        let resources = root.join("DimensionsNavigation");
        fs::create_dir_all(resources.join("mods")).unwrap();
        fs::write(resources.join("libT1Activation.dylib"), []).unwrap();
        for jar in NAVIGATION_JARS {
            fs::write(resources.join("mods").join(jar), []).unwrap();
        }
        Navigation {
            attempt: "018f47f2-68ab-7d8c-90ef-0123456789ab".into(),
            nonce: "018f47f2-68ab-7d8c-90ef-abcdef012345".into(),
            port: 32123,
            resources,
        }
    }

    fn fabric_mod(path: &Path, id: &str) {
        let file = File::create(path).unwrap();
        let mut archive = zip::ZipWriter::new(file);
        archive
            .start_file("fabric.mod.json", zip::write::SimpleFileOptions::default())
            .unwrap();
        write!(
            archive,
            r#"{{"schemaVersion":1,"id":"{id}","version":"1"}}"#
        )
        .unwrap();
        archive.finish().unwrap();
    }

    #[test]
    fn navigation_adds_only_missing_fabric_modules_to_one_command() {
        let root = tempfile::tempdir().unwrap();
        let game = root.path().join("game");
        fs::create_dir_all(game.join("mods")).unwrap();
        fabric_mod(
            &game.join("mods/fabric-api-0.140.0+1.21.11.jar"),
            "fabric-api",
        );
        fs::write(game.join("mods/fabric-api-base-old.jar.disabled"), []).unwrap();
        let navigation = navigation(root.path());
        let row = instance(root.path(), &create_instance(root.path())).unwrap();
        let command = command_with_navigation(
            installation(21, "release", "29"),
            &row,
            LaunchPaths {
                game: &game,
                cache: root.path(),
                temp: root.path(),
            },
            None,
            None,
            Some(&navigation),
        )
        .unwrap();
        let args = command
            .get_args()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        let mods = args
            .iter()
            .find(|arg| arg.starts_with("-Dfabric.addMods="))
            .unwrap();
        assert!(mods.contains(NAVIGATION_JARS[0]));
        assert!(!mods.contains(NAVIGATION_JARS[1]));
        assert!(args.iter().any(|arg| arg == "-Dt1.port=32123"));
        assert!(args.iter().any(|arg| arg.starts_with("-Dt1.activation=")));
        let cp = args.iter().position(|arg| arg == "-cp").unwrap();
        assert!(args[..cp].iter().any(|arg| arg.starts_with("-Dt1.port=")));
        assert_eq!(fs::read_dir(game.join("mods")).unwrap().count(), 2);
    }

    #[test]
    fn navigation_compatibility_has_one_exact_version_tuple() {
        let root = tempfile::tempdir().unwrap();
        let id = create_instance(root.path());
        let mut row = instance(root.path(), &id).unwrap();
        row.version = "1.21.11".into();
        row.loader = Loader::Fabric("0.20.1".into());
        assert!(game_navigation_compatible_on(&row, || Some(14)));
        assert!(!game_navigation_compatible_on(&row, || Some(13)));
        assert!(!game_navigation_compatible_on(&row, || None));
        row.version = "1.21.10".into();
        assert!(!game_navigation_compatible_on(&row, || unreachable!()));
        row.version = "1.21.11".into();
        row.loader = Loader::Fabric("0.20.0".into());
        assert!(!game_navigation_compatible_on(&row, || unreachable!()));
        row.loader = Loader::Vanilla;
        assert!(!game_navigation_compatible_on(&row, || unreachable!()));
    }

    #[test]
    fn navigation_requires_every_selected_resource() {
        let root = tempfile::tempdir().unwrap();
        let navigation = navigation(root.path());
        fs::remove_file(navigation.resources.join("mods").join(NAVIGATION_JARS[2])).unwrap();
        assert!(navigation_mods(root.path(), &navigation).is_err());
    }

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
    fn attempt_log_replaces_previous_log_only_when_published() {
        let game = tempfile::tempdir().unwrap();
        let launcher = game.path().join("launcher.log");
        fs::write(&launcher, b"previous").unwrap();
        let attempt = uuid::Uuid::now_v7().to_string();
        let candidate = AttemptLog::new(game.path(), &attempt).unwrap();
        fs::write(candidate.path(), b"candidate").unwrap();
        assert_eq!(fs::read(&launcher).unwrap(), b"previous");
        drop(candidate.publish().unwrap());
        assert_eq!(fs::read(&launcher).unwrap(), b"candidate");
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

    pub(super) fn installation(major: u32, kind: &str, index: &str) -> Installation {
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
                assert!(demo_args.contains(&"AuthenticatedLaunch"));
                assert!(demo_args.contains(&"--wait-for-launcher"));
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
            assert_eq!(entry.next(), Some("AuthenticatedLaunch"));
            assert_eq!(entry.next(), Some("--wait-for-launcher"));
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
    fn server_override_requires_an_ordinary_player_launch() {
        let server = Some("play.example.org:25565");
        for mode in [
            Launch::Local("local"),
            Launch::Profile("account"),
            Launch::Offline("account"),
        ] {
            validate_launch(&mode, server).unwrap();
            assert!(validate_launch(&mode, Some("host:0")).is_err());
        }
        assert!(validate_launch(&Launch::Demo, server).is_err());
        assert!(validate_launch(&Launch::Verify, server).is_err());
    }

    #[test]
    fn legacy_player_is_not_launchable_and_its_files_are_untouched() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path();
        let id = create_instance(root);
        let marker = root.join("development").join(format!("{id}.json"));
        fs::create_dir(marker.parent().unwrap()).unwrap();
        fs::write(&marker, b"old marker").unwrap();
        assert!(instance_lock(root, &id).is_err());
        assert!(!root.join("games").join(&id).exists());
        assert_eq!(fs::read(marker).unwrap(), b"old marker");
    }

    #[test]
    fn offline_miss_is_actionable_before_auth_or_spawn_and_releases_the_instance() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = create_instance(root);
        let cancel = std::sync::Arc::new(AtomicBool::new(false));
        let phases = std::sync::Mutex::new(Vec::new());
        let attempt = |mode| {
            crate::operation::with_cancellation(cancel.clone(), || {
                run(
                    root,
                    &id,
                    mode,
                    InstallOptions::default(),
                    &cancel,
                    &|phase, _, _, _, _| phases.lock().unwrap().push(phase),
                    Destination {
                        server: None,
                        world_id: None,
                    },
                )
            })
        };
        attempt(Launch::Offline("selected")).unwrap();
        assert!(*phases.lock().unwrap() == [Phase::Metadata, Phase::MissingFiles]);
        assert!(!root.join("sessions").exists());
        drop(instance_lock(root, &id).unwrap());
        phases.lock().unwrap().clear();
        crate::network::save(
            root,
            crate::network::Settings {
                offline: true,
                ..Default::default()
            },
        )
        .unwrap();
        attempt(Launch::Local("local")).unwrap();
        assert!(*phases.lock().unwrap() == [Phase::Metadata, Phase::MissingFiles]);
        assert!(!root.join("sessions").exists());
    }

    #[test]
    fn failed_preflight_cannot_replace_prior_diagnostics() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let id = create_instance(root);
        let game = game_dir(root, &id).unwrap();
        fs::write(game.join("launcher.log"), b"previous failure").unwrap();
        let err = run(
            root,
            &id,
            Launch::Verify,
            InstallOptions::default(),
            &AtomicBool::new(false),
            &|_, _, _, _, _| {},
            Destination {
                server: Some("bad host"),
                world_id: None,
            },
        )
        .unwrap_err();
        assert!(!err.is_empty());
        assert_eq!(log_report(&game).unwrap().text, "previous failure");
        assert!(!root.join("sessions").exists());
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
        let (prefix, full) = complete_log_report(tmp.path()).unwrap();
        assert_eq!(prefix, "[redacted]\n");
        assert_eq!(full.text, report.text);
        assert_eq!(full.line, report.line);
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
