use crate::{
    accounts, download, fabric, java, jre,
    library::{self, Instance},
    manifest, microsoft, preferences,
};
use std::{
    env,
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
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
    library::list(&root.join("instances"))?
        .into_iter()
        .find(|row| row.id == id && !row.archived)
        .ok_or_else(|| "Select an active instance.".into())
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
    lock(&game_dir(root, id)?)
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
    index: &'static str,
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
    let release = manifest::release(&row.version)?;
    let (index, vanilla) = manifest::parse(&row.version, &read(manifest::version(&row.version)?)?)?;
    let assets = manifest::assets(&read(index)?)?;
    let libraries = if row.fabric {
        let mut all = fabric::libraries(&row.version)?;
        all.extend(vanilla);
        all
    } else {
        vanilla
    };
    report(Phase::Java, 0, 0, 0, 0);
    let config = preferences::load(cache.parent().ok_or("Invalid runtime directory")?)?;
    let path = if release.major == 21 {
        config.java21
    } else {
        config.java25
    };
    let java = if !path.is_empty() {
        java::configured(Path::new(&path), release.major)?
    } else if let Ok(path) = java::discover(cache, release.major) {
        path
    } else {
        jre::provision(cache, release.major, cancel, &|n, t, bytes, left| {
            report(Phase::Java, n, t, bytes, left)
        })?
    };
    for (phase, files) in [(Phase::Libraries, &libraries), (Phase::Assets, &assets)] {
        report(phase, 0, 0, 0, 0);
        download::fetch_game(
            cache,
            files,
            cancel,
            &|n, t, bytes, left| report(phase, n, t, bytes, left),
            mirror,
        )?;
    }
    Ok(Installation {
        java,
        libraries: libraries.into_iter().map(|f| cache.join(f.path)).collect(),
        index: release.index,
    })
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

fn command(
    install: Installation,
    row: &Instance,
    game: &Path,
    cache: &Path,
    temp: &Path,
    profile: &microsoft::Identity,
) -> Result<Command, String> {
    if !(1024..=32768).contains(&row.memory_mb) {
        return Err("Invalid memory limit".into());
    }
    let mut cmd = Command::new(install.java);
    cmd.current_dir(game)
        .env("HOME", game)
        .env("TMPDIR", temp)
        .env_remove("JAVA_TOOL_OPTIONS")
        .env_remove("_JAVA_OPTIONS")
        .env_remove("JDK_JAVA_OPTIONS");
    if cfg!(target_os = "macos") {
        cmd.arg("-XstartOnFirstThread");
    }
    cmd.arg("-Xms256m").arg(format!("-Xmx{}M", row.memory_mb));
    if row.version != "1.21.11" {
        cmd.args([
            "--enable-native-access=ALL-UNNAMED",
            "-XX:StackShadowPages=32",
            "--add-exports",
            "java.base/jdk.internal.misc=ALL-UNNAMED",
        ]);
    }
    let main = if row.fabric {
        cmd.args([
            "-XX:+UnlockDiagnosticVMOptions",
            "-XX:-UseBASE64Intrinsics",
            "-DFabricMcEmu= net.minecraft.client.main.Main ",
        ]);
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
    cmd.arg("-cp")
        .arg(classpath)
        .args([
            "AuthenticatedLaunch",
            main,
            "--username",
            &profile.name,
            "--uuid",
            &profile.id,
            "--clientId",
            microsoft::CLIENT_ID,
            "--userType",
            "msa",
            "--version",
            &row.version,
            "--versionType",
            "release",
            "--gameDir",
        ])
        .arg(game)
        .arg("--assetsDir")
        .arg(cache.join("assets"))
        .args([
            "--assetIndex",
            install.index,
            "--width",
            "960",
            "--height",
            "540",
        ])
        .stdin(Stdio::piped());
    Ok(cmd)
}

fn startup_evidence(path: &Path) -> Result<bool, String> {
    let mut file = File::open(path).map_err(message)?;
    let mut bytes = Vec::new();
    Read::by_ref(&mut file)
        .take(4 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(message)?;
    let log = String::from_utf8_lossy(&bytes);
    if log.contains("GLFW error 65545: NSGL: Failed to find a suitable pixel format") {
        return Err("Minecraft could not create an accelerated OpenGL window. Try a Mac with hardware OpenGL support.".into());
    }
    Ok(log.lines().any(|line| {
        line.contains("[Render thread/INFO]: Created: ")
            && line.contains("minecraft:textures/atlas/gui.png-atlas")
    }))
}

pub fn log_tail(game: &Path) -> Result<String, String> {
    let path = game.join("launcher.log");
    if !path.symlink_metadata().map_err(message)?.is_file() {
        return Err("Invalid log file".into());
    }
    let mut f = File::open(path).map_err(message)?;
    f.seek(SeekFrom::Start(
        f.metadata().map_err(message)?.len().saturating_sub(65536),
    ))
    .map_err(message)?;
    let mut bytes = Vec::new();
    f.take(65536).read_to_end(&mut bytes).map_err(message)?;
    Ok(String::from_utf8_lossy(&bytes)
        .lines()
        .filter(|line| {
            let lower = line.to_ascii_lowercase();
            ![
                "token",
                "bearer ",
                "authorization",
                "xbl3.0",
                "session id",
                "eyj",
            ]
            .iter()
            .any(|s| lower.contains(s))
        })
        .collect::<Vec<_>>()
        .join("\n"))
}

/// None verifies the installation only. A game always requires an explicitly selected account.
pub fn run(
    root: &Path,
    id: &str,
    account: Option<&str>,
    mirror: bool,
    cancel: &AtomicBool,
    report: &Report<'_>,
) -> Result<(), String> {
    let _instance = instance_lock(root, id)?;
    let preparation = lock(root)?;
    let row = instance(root, id)?;
    let cache = directory(root, "runtime")?;
    let installed = install(&cache, &row, mirror, cancel, report)?;
    let Some(account) = account else {
        return Ok(());
    };
    report(Phase::Authorizing, 0, 0, 0, 0);
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    let identity = accounts::authorize(root, account)?;
    report(Phase::Starting, 0, 0, 0, 0);
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    let game = game_dir(root, id)?;
    let temp = tempfile::tempdir_in(&game).map_err(message)?;
    fs::write(
        temp.path().join("AuthenticatedLaunch.class"),
        include_bytes!(concat!(env!("OUT_DIR"), "/AuthenticatedLaunch.class")),
    )
    .map_err(message)?;
    graphics(&game, row.version == "26.4.1" && virtual_mac()).map_err(message)?;
    let log_path = game.join("launcher.log");
    let log = tempfile::NamedTempFile::new_in(&game)
        .map_err(message)?
        .persist(&log_path)
        .map_err(|e| e.to_string())?;
    let mut child = command(installed, &row, &game, &cache, temp.path(), &identity)?
        .stdout(log.try_clone().map_err(message)?)
        .stderr(log)
        .spawn()
        .map_err(|e| format!("Could not start Java: {e}"))?;
    let sent = child
        .stdin
        .take()
        .unwrap()
        .write_all(identity.token.as_bytes());
    drop(identity);
    if sent.is_err() {
        let _ = child.wait();
        return Err("Could not deliver Minecraft credentials.".into());
    }
    drop(preparation);
    report(Phase::Running(child.id()), 0, 0, 0, 0);
    let status = child.wait().map_err(message)?;
    let reached_ui = startup_evidence(&log_path)?;
    if !status.success() {
        if let Ok(log) = log_tail(&game)
            && let Some(reason) = crate::diagnostics::diagnose(&log)
        {
            return Err(reason.into());
        }
        return Err(format!(
            "Minecraft exited with {status}. Check the session log."
        ));
    }
    if reached_ui {
        library::played(&root.join("instances"), id)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_instances_can_run_but_not_twice() {
        let root = tempfile::tempdir().unwrap();
        let create = || {
            library::create(
                &root.path().join("instances"),
                "Game".into(),
                "26.3".into(),
                false,
            )
            .unwrap()
            .id
        };
        let first = create();
        let second = create();
        let guard = instance_lock(root.path(), &first).unwrap();
        assert!(instance_lock(root.path(), &first).is_err());
        assert!(instance_lock(root.path(), &second).is_ok());
        drop(guard);
        assert!(instance_lock(root.path(), &first).is_ok());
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
    #[test]
    fn real_profiles_use_private_input_and_versioned_entry_points() {
        let root = tempfile::tempdir().unwrap();
        let game = Path::new("test game");
        let identity = microsoft::Identity {
            id: "1234567890abcdef1234567890abcdef".into(),
            name: "Player".into(),
            token: "must-not-leak".into(),
        };
        for (version, index) in [("1.21.11", "29"), ("26.3", "34"), ("26.4.1", "36")] {
            for fabric in [false, true] {
                let row =
                    library::create(root.path(), "game".into(), version.into(), fabric).unwrap();
                let cmd = command(
                    Installation {
                        java: "java".into(),
                        libraries: vec!["a b.jar".into()],
                        index,
                    },
                    &row,
                    game,
                    Path::new("cache"),
                    Path::new("temp"),
                    &identity,
                )
                .unwrap();
                let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
                assert!(!format!("{cmd:?}").contains(&identity.token));
                assert!(!args.contains(&"--demo"));
                assert!(!args.contains(&"--accessToken"));
                assert!(args.windows(2).any(|a| a == ["--gameDir", "test game"]));
                assert!(args.windows(2).any(|a| a == ["--assetIndex", index]));
                assert!(args.contains(&"AuthenticatedLaunch"));
                assert_eq!(
                    args.contains(&"net.fabricmc.loader.impl.launch.knot.KnotClient"),
                    fabric
                );
            }
        }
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
        assert!(startup_evidence(&file).is_err());
        assert!(!log_tail(tmp.path()).unwrap().contains("secret"));
        fs::write(
            &file,
            "[Render thread/INFO]: Created: 1024x1024x0 minecraft:textures/atlas/gui.png-atlas",
        )
        .unwrap();
        assert!(startup_evidence(&file).unwrap());
    }
}
