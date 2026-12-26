use crate::{download, java, jre, library, manifest};
use std::{
    env,
    fs::{self, File},
    io::{self, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Metadata,
    Java,
    Libraries,
    Assets,
    Starting,
    Running,
}

type Report<'a> = dyn Fn(Phase, usize, usize) + Sync + 'a;

fn message(e: io::Error) -> String {
    e.to_string()
}

fn directory(root: &Path, name: &str) -> Result<PathBuf, String> {
    let path = root.join(name);
    fs::create_dir_all(&path).map_err(message)?;
    if path
        .symlink_metadata()
        .map_err(message)?
        .file_type()
        .is_dir()
    {
        Ok(path)
    } else {
        Err(format!("Not a private directory: {}", path.display()))
    }
}

fn supported(root: &Path, id: &str) -> Result<(), String> {
    let valid = library::list(&root.join("instances"))?
        .into_iter()
        .any(|row| row.id == id && row.version == "26.4.1" && !row.fabric);
    valid
        .then_some(())
        .ok_or_else(|| "Select an existing Minecraft 26.4.1 Vanilla instance.".into())
}

struct Installation {
    java: PathBuf,
    classpath: std::ffi::OsString,
}

fn install(cache: &Path, cancel: &AtomicBool, report: &Report<'_>) -> Result<Installation, String> {
    report(Phase::Metadata, 0, 0);
    let read = |file: download::Artifact| {
        download::fetch(cache, std::slice::from_ref(&file), cancel, &|_, _| {})?;
        fs::read(cache.join(file.path)).map_err(message)
    };
    let (index, libraries) = manifest::parse(&read(manifest::version())?)?;
    let assets = manifest::assets(&read(index)?)?;
    report(Phase::Java, 0, 0);
    let java = match java::discover(cache) {
        Ok(path) => path,
        Err(_) => jre::provision(cache, cancel, &|n, t| report(Phase::Java, n, t))?,
    };
    for (phase, files) in [(Phase::Libraries, &libraries), (Phase::Assets, &assets)] {
        report(phase, 0, files.len());
        download::fetch(cache, files, cancel, &|n, t| report(phase, n, t))?;
    }
    let classpath = env::join_paths(libraries.iter().map(|file| cache.join(&file.path)))
        .map_err(|_| "Invalid Java classpath separator in data directory".to_string())?;
    Ok(Installation { java, classpath })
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
        // MoltenVK renders black on the virtual GPU. Unversioned options are reset on migration.
        match File::create_new(game.join("options.txt")) {
            Ok(mut f) => f.write_all(b"version:5141\npreferredGraphicsBackend:\"opengl\"\n")?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn command(installation: Installation, game: &Path, cache: &Path, temp: &Path) -> Command {
    let mut cmd = Command::new(installation.java);
    cmd.current_dir(game)
        .env("HOME", game)
        .env("TMPDIR", temp)
        .env_remove("JAVA_TOOL_OPTIONS")
        .env_remove("_JAVA_OPTIONS")
        .env_remove("JDK_JAVA_OPTIONS");
    if cfg!(target_os = "macos") {
        cmd.arg("-XstartOnFirstThread");
    }
    cmd.args([
        "-Xms256m",
        "-Xmx2G",
        "--enable-native-access=ALL-UNNAMED",
        "-XX:StackShadowPages=32",
        "--add-exports",
        "java.base/jdk.internal.misc=ALL-UNNAMED",
    ]);
    for (key, path) in [("user.home", game), ("java.io.tmpdir", temp)] {
        let mut property = std::ffi::OsString::from(format!("-D{key}="));
        property.push(path);
        cmd.arg(property);
    }
    cmd.arg("-cp")
        .arg(installation.classpath)
        .args([
            "net.minecraft.client.main.Main",
            "--demo",
            "--username",
            "DemoPlayer",
            "--accessToken",
            "0",
            "--version",
            "26.4.1",
            "--versionType",
            "release",
            "--gameDir",
        ])
        .arg(game)
        .arg("--assetsDir")
        .arg(cache.join("assets"))
        .args(["--assetIndex", "36", "--width", "960", "--height", "540"]);
    cmd
}

/// Blocks until the child exits. Cancellation is only allowed before Starting.
pub fn play_demo(
    root: &Path,
    id: &str,
    cancel: &AtomicBool,
    report: &Report<'_>,
) -> Result<(), String> {
    supported(root, id)?;
    let cache = directory(root, "runtime")?;
    let game = directory(&directory(root, "games")?, id)?;
    let lock = File::options()
        .create(true)
        .truncate(false)
        .write(true)
        .open(root.join("runtime.lock"))
        .map_err(message)?;
    lock.try_lock()
        .map_err(|_| "Another game session is active".to_string())?;
    let installation = install(&cache, cancel, report)?;
    report(Phase::Starting, 0, 0);
    if cancel.load(Ordering::Acquire) {
        return Err("Cancelled".into());
    }
    let temp = tempfile::tempdir_in(&game).map_err(message)?;
    graphics(&game, virtual_mac()).map_err(message)?;
    let log_path = game.join("launcher.log");
    let log = tempfile::NamedTempFile::new_in(&game)
        .map_err(message)?
        .persist(&log_path)
        .map_err(|e| e.to_string())?;
    let mut child = command(installation, &game, &cache, temp.path())
        .stdout(log.try_clone().map_err(message)?)
        .stderr(log)
        .spawn()
        .map_err(|e| format!("Could not start Java 25: {e}"))?;
    report(Phase::Running, 0, 0);
    let status = child.wait().map_err(message)?;
    if !status.success() {
        return Err(format!(
            "Minecraft exited with {status}. Log: {}",
            log_path.display()
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
    fn launch_only_accepts_persisted_vanilla_target() {
        let root = tempfile::tempdir().unwrap();
        let create = |version: &str, fabric| {
            library::create(
                &root.path().join("instances"),
                "../demo".into(),
                version.into(),
                fabric,
            )
            .unwrap()
            .id
        };
        for id in [
            "../bad".into(),
            create("26.3", false),
            create("26.4.1", true),
        ] {
            assert!(supported(root.path(), &id).is_err());
        }
        assert!(supported(root.path(), &create("26.4.1", false)).is_ok());
    }

    #[test]
    fn demo_uses_separate_arguments_even_with_spaces() {
        let game = Path::new("test game");
        let command = command(
            Installation {
                java: "java".into(),
                classpath: "a b.jar".into(),
            },
            game,
            Path::new("cache"),
            Path::new("temporary"),
        );
        let args: Vec<_> = command.get_args().map(|s| s.to_str().unwrap()).collect();
        assert!(args.contains(&"--demo"));
        assert!(
            args.windows(2)
                .any(|pair| pair == ["--gameDir", "test game"])
        );
        assert!(args.windows(2).any(|pair| pair == ["-cp", "a b.jar"]));
        assert_eq!(command.get_current_dir(), Some(game));
    }
}
