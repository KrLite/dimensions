use std::{
    env::{
        self,
        consts::{ARCH, OS},
    },
    fs, io,
    path::{Path, PathBuf},
};

const JAVA: &str = if cfg!(windows) { "java.exe" } else { "java" };

pub(crate) fn component(major: u32) -> Result<&'static str, String> {
    match major {
        8 => Ok("jre-legacy"),
        17 => Ok("java-runtime-gamma"),
        21 => Ok("java-runtime-delta"),
        25 => Ok("java-runtime-epsilon"),
        _ => Err(format!("Unsupported Java version: {major}")),
    }
}

pub fn configured(path: &Path, major: u32) -> Result<PathBuf, String> {
    component(major)?;
    let check = |candidate| inspect(candidate, major, crate::preferences::checked_metadata);
    let java = if path.file_name().is_some_and(|name| name == JAVA)
        && path.parent().is_some_and(|bin| bin.ends_with("bin"))
    {
        check(path.to_owned())
    } else {
        candidates(path).find_map(check)
    };
    java.ok_or_else(|| {
        format!("Choose a Java {major} executable, home or bundle for {OS} ({ARCH}) without links")
    })
}

pub fn discover(cache: &Path, major: u32) -> Result<PathBuf, String> {
    let component = component(major)?;
    let runtime = cache.join("java").join(component);
    from_installation(&runtime, major)
        .or_else(|| {
            // Mojang publishes the same x64 Java 17 build for 1.18 under beta.
            if major == 17 {
                from_installation(&cache.join("java/java-runtime-beta"), major)
            } else {
                None
            }
        })
        .or_else(|| env::var_os("JAVA_HOME").filter(|p| !p.is_empty()).and_then(|p| {
            from_installation(Path::new(&p), major)
        }))
        .or_else(|| installed(major, component))
        .or_else(|| {
            env::split_paths(&env::var_os("PATH")?)
                .filter(|dir| !dir.as_os_str().is_empty())
                .find_map(|dir| executable(dir.join(JAVA), major))
        })
        .ok_or_else(|| format!(
            "Java {major} for {OS} ({ARCH}) not found. Install a matching JDK {major} and set JAVA_HOME to its home directory, or place the runtime in {}.",
            runtime.display()
        ))
}

fn installed(major: u32, component: &str) -> Option<PathBuf> {
    let data = dirs::data_dir();
    let local = dirs::data_local_dir().filter(|path| Some(path) != data.as_ref());
    for data in data.into_iter().chain(local) {
        let root = data.join("FjordLauncher/java");
        if let Some(java) = in_directory(&root, major) {
            return Some(java);
        }
        // Mojang's platform-specific layout repeats the runtime name below the platform.
        let runtime = root.join(component);
        if let Some(java) = children(&runtime)
            .find_map(|platform| from_installation(&platform.join(component), major))
        {
            return Some(java);
        }
    }

    if let Some(home) = dirs::home_dir() {
        for dir in [
            "Library/Java/JavaVirtualMachines",
            ".jdks",
            ".sdkman/candidates/java",
        ] {
            if let Some(java) = in_directory(&home.join(dir), major) {
                return Some(java);
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        let versioned = format!("openjdk@{major}");
        for prefix in ["/opt/homebrew/opt", "/usr/local/opt"] {
            for formula in [versioned.as_str(), "openjdk"] {
                if let Some(java) = from_installation(&Path::new(prefix).join(formula), major) {
                    return Some(java);
                }
            }
        }
        in_directory(Path::new("/Library/Java/JavaVirtualMachines"), major)
    }
    #[cfg(windows)]
    {
        let root = PathBuf::from(env::var_os("ProgramFiles")?);
        [
            "Java",
            "Eclipse Adoptium",
            "Microsoft",
            "Amazon Corretto",
            "Zulu",
        ]
        .into_iter()
        .find_map(|vendor| in_directory(&root.join(vendor), major))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        ["/usr/lib/jvm", "/usr/java", "/opt/java"]
            .into_iter()
            .find_map(|dir| in_directory(Path::new(dir), major))
    }
}

fn children(root: &Path) -> impl Iterator<Item = PathBuf> {
    let mut paths: Vec<_> = fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .collect();
    paths.sort_unstable();
    paths.into_iter()
}

fn in_directory(root: &Path, major: u32) -> Option<PathBuf> {
    children(root).find_map(|path| from_installation(&path, major))
}

fn candidates(root: &Path) -> impl Iterator<Item = PathBuf> {
    ["jre.bundle/Contents/Home/bin", "bin", "Contents/Home/bin"]
        .into_iter()
        .map(move |bin| root.join(bin).join(JAVA))
}

fn from_installation(root: &Path, major: u32) -> Option<PathBuf> {
    candidates(root).find_map(|path| executable(path, major))
}

fn executable(path: PathBuf, major: u32) -> Option<PathBuf> {
    // Resolve PATH shims such as /usr/bin/java -> /etc/alternatives/java first.
    inspect(path.canonicalize().ok()?, major, |p| p.metadata())
}

fn inspect(
    path: PathBuf,
    major: u32,
    metadata: impl Fn(&Path) -> io::Result<fs::Metadata>,
) -> Option<PathBuf> {
    if cfg!(target_os = "macos") && path == Path::new("/usr/bin/java") {
        return None;
    }
    let executable = metadata(&path).ok()?;
    if !executable.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if executable.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    let release = path.parent()?.parent()?.join("release");
    if !metadata(&release).ok()?.is_file() {
        return None;
    }
    let release = fs::read_to_string(release).ok()?;
    if compatible(&release, OS, ARCH, major) {
        return Some(path);
    }
    // jlink runtimes bundled with Minecraft may contain only JAVA_VERSION and
    // MODULES. Read the launcher header rather than executing it during discovery.
    if major >= 17
        && !release
            .lines()
            .any(|s| s.starts_with("OS_NAME=") || s.starts_with("OS_ARCH="))
        && release.lines().any(|s| s.starts_with("MODULES="))
        && matches_major(&release, major)
        && native_launcher(&path).ok()?
    {
        return Some(path);
    }
    None
}

fn native_launcher(path: &Path) -> io::Result<bool> {
    use std::io::{Read, Seek, SeekFrom};
    let mut file = fs::File::open(path)?;
    let mut header = [0; 16];
    file.read_exact(&mut header)?;
    Ok(match OS {
        "macos" => {
            let cpu = u32::from_le_bytes(header[4..8].try_into().unwrap());
            header[..4] == [0xcf, 0xfa, 0xed, 0xfe]
                && header[12..16] == 2u32.to_le_bytes()
                && matches!(
                    (ARCH, cpu),
                    ("aarch64", 0x0100000c) | ("x86_64", 0x01000007)
                )
        }
        "linux" if header.starts_with(b"\x7fELF\x02\x01") => {
            file.read_exact(&mut header[..4])?;
            let machine = u16::from_le_bytes([header[2], header[3]]);
            matches!((ARCH, machine), ("x86_64", 62) | ("aarch64", 183))
                && matches!(u16::from_le_bytes([header[0], header[1]]), 2 | 3)
        }
        "windows" if header.starts_with(b"MZ") => {
            file.seek(SeekFrom::Start(0x3c))?;
            let mut offset = [0; 4];
            file.read_exact(&mut offset)?;
            file.seek(SeekFrom::Start(u32::from_le_bytes(offset).into()))?;
            file.read_exact(&mut header[..6])?;
            let machine = u16::from_le_bytes([header[4], header[5]]);
            header.starts_with(b"PE\0\0")
                && matches!((ARCH, machine), ("x86_64", 0x8664) | ("aarch64", 0xaa64))
        }
        _ => false,
    })
}

fn matches_major(release: &str, major: u32) -> bool {
    release
        .lines()
        .find_map(|line| line.strip_prefix("JAVA_VERSION="))
        .and_then(|version| {
            let version = version.trim().trim_matches('"');
            if version == "1.8" || version.starts_with("1.8.") {
                return Some(8);
            }
            version.split(['.', '-', '+']).next()?.parse::<u32>().ok()
        })
        == Some(major)
}

fn compatible(release: &str, os: &str, arch: &str, major: u32) -> bool {
    let field = |key: &str| {
        release.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name == key).then(|| value.trim().trim_matches('"'))
        })
    };
    let Some(name) = field("OS_NAME") else {
        return false;
    };
    let Some(cpu) = field("OS_ARCH") else {
        return false;
    };
    matches_major(release, major)
        && (name.eq_ignore_ascii_case(os)
            || (os == "macos" && matches!(name, "Darwin" | "Mac OS X")))
        && (cpu == arch
            || matches!(
                (arch, cpu),
                ("x86_64", "amd64" | "x64") | ("aarch64", "arm64")
            ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn install(home: &Path, version: &str) -> PathBuf {
        let bin = home.join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(
            home.join("release"),
            format!("JAVA_VERSION=\"{version}\"\nOS_NAME=\"{OS}\"\nOS_ARCH=\"{ARCH}\"\n"),
        )
        .unwrap();
        let java = bin.join(JAVA);
        fs::write(&java, b"").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&java, fs::Permissions::from_mode(0o755)).unwrap();
        }
        java.canonicalize().unwrap()
    }

    #[test]
    fn configured_accepts_only_the_selected_matching_executable_home_or_bundle() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let bundle = root.join("jdk.jdk");
        let home = bundle.join("Contents/Home");
        let java = install(&home, "21.0.13");
        for selection in [&java, &home, &bundle] {
            assert_eq!(configured(selection, 21).unwrap(), java);
            assert!(configured(selection, 25).is_err());
        }
        assert!(configured(&java, 17).is_err());
        assert!(configured(&home.join("bin"), 21).is_err());
        let other = home.join("bin/other");
        fs::copy(&java, &other).unwrap();
        assert!(configured(&other, 21).is_err());
        fs::write(
            home.join("release"),
            format!("JAVA_VERSION=21\nOS_NAME={OS}\nOS_ARCH=other"),
        )
        .unwrap();
        assert!(configured(&home, 21).is_err());
    }

    #[test]
    fn preferences_validate_both_selections_before_relocating_games() {
        use crate::preferences::{Preferences, load, save};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let jdk = root.join("jdk");
        let java = install(&jdk, "21");
        let runtime = root.join("runtime");
        install(&runtime.join("jre.bundle/Contents/Home"), "25");
        let mut value = Preferences {
            java21: java.to_str().unwrap().into(),
            java25: runtime.to_str().unwrap().into(),
            ..Preferences::default()
        };
        save(&root, value.clone()).unwrap();
        assert_eq!(load(&root).unwrap(), value);
        let games = root.join("new");
        value.games = games.to_str().unwrap().into();
        value.java25 = value.java21.clone();
        assert!(save(&root, value.clone()).is_err());
        assert!(!games.exists());
        value.java25.clear();
        fs::remove_file(java).unwrap();
        assert!(save(&root, value).is_err());
        assert!(!games.exists());
        save(&root, Preferences::default()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn configured_rejects_links_and_non_executables() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let home = root.join("jdk");
        let java = install(&home, "25");
        let alias = root.join("alias");
        symlink(&home, &alias).unwrap();
        assert!(configured(&alias, 25).is_err());
        fs::set_permissions(&java, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(configured(&java, 25).is_err());
        fs::set_permissions(&java, fs::Permissions::from_mode(0o755)).unwrap();
        let release = home.join("release");
        let other = root.join("metadata");
        fs::rename(&release, &other).unwrap();
        symlink(other, release).unwrap();
        assert!(configured(&java, 25).is_err());
    }

    #[test]
    fn cache_prefers_bundle_then_falls_back_to_flat_runtime() {
        let cache = tempfile::tempdir().unwrap();
        let root = cache.path().join("java/java-runtime-epsilon");
        let delta = install(&cache.path().join("java/java-runtime-delta"), "21.0.13");
        let flat = install(&root, "25");
        let bundle = install(&root.join("jre.bundle/Contents/Home"), "25.0.1");
        assert_eq!(discover(cache.path(), 21).unwrap(), delta);
        assert_eq!(discover(cache.path(), 25).unwrap(), bundle);
        fs::remove_file(bundle).unwrap();
        assert_eq!(discover(cache.path(), 25).unwrap(), flat);
        let beta = install(&cache.path().join("java/java-runtime-beta"), "17.0.21.1");
        let legacy = install(&cache.path().join("java/jre-legacy"), "1.8.0_202");
        assert_eq!(discover(cache.path(), 17).unwrap(), beta);
        assert_eq!(discover(cache.path(), 8).unwrap(), legacy);
        assert_eq!(configured(&legacy, 8).unwrap(), legacy);
        assert!(configured(&legacy, 17).is_err());
        assert!(discover(cache.path(), 16).is_err());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn jlink_uses_native_mach_header_only_when_both_platform_fields_are_absent() {
        let tmp = tempfile::tempdir().unwrap();
        let home = tmp.path().canonicalize().unwrap();
        let java = install(&home, "25");
        let info = "JAVA_VERSION=\"25.0.1\"\nMODULES=\"java.base\"\n";
        fs::write(home.join("release"), info).unwrap();
        assert!(configured(&home, 25).is_err());
        let mut header = [
            0xcf,
            0xfa,
            0xed,
            0xfe,
            if ARCH == "aarch64" { 12 } else { 7 },
            0,
            0,
            1,
            0,
            0,
            0,
            0,
            2,
            0,
            0,
            0,
        ];
        fs::write(&java, header).unwrap();
        assert_eq!(configured(&home, 25).unwrap(), java);
        assert!(configured(&home, 21).is_err());
        header[4] ^= 11;
        fs::write(&java, header).unwrap();
        assert!(configured(&home, 25).is_err());
        header[4] ^= 11;
        fs::write(&java, header).unwrap();
        fs::write(home.join("release"), format!("{info}OS_NAME=Linux")).unwrap();
        assert!(configured(&home, 25).is_err());
    }

    #[test]
    fn requires_matching_release_metadata() {
        let mac = "JAVA_VERSION=\"25.0.2\"\nOS_NAME=\"Darwin\"\nOS_ARCH=\"arm64\"";
        assert!(compatible(mac, "macos", "aarch64", 25));
        assert!(!compatible(mac, "macos", "aarch64", 21));
        assert!(!compatible(mac, "macos", "x86_64", 25));
        assert!(!compatible(mac, "linux", "aarch64", 25));
        assert!(!compatible("JAVA_VERSION=25", "linux", "x86_64", 25));
        let linux = "OS_ARCH=amd64\nOS_NAME=Linux\nJAVA_VERSION=21";
        assert!(compatible(linux, "linux", "x86_64", 21));
        assert!(!compatible(&format!("{linux}0"), "linux", "x86_64", 21));
        let legacy = "OS_ARCH=amd64\nOS_NAME=Windows\nJAVA_VERSION=\"1.8.0_51\"";
        assert!(compatible(legacy, "windows", "x86_64", 8));
        assert!(!compatible(legacy, "windows", "aarch64", 8));
        assert!(!matches_major("JAVA_VERSION=1.80.0_21", 8));
        assert!(!matches_major("JAVA_VERSION=1.17.0", 17));
    }

    #[test]
    fn skips_incompatible_installations() {
        let root = tempfile::tempdir().unwrap();
        let delta = install(&root.path().join("jdk-21"), "21.0.8");
        let java = install(&root.path().join("jdk-25.jdk/Contents/Home"), "25");
        assert_eq!(in_directory(root.path(), 21), Some(delta));
        assert_eq!(in_directory(root.path(), 25), Some(java));
    }

    #[cfg(unix)]
    #[test]
    fn follows_path_links_but_requires_execute_permission() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = tempfile::tempdir().unwrap();
        let java = install(&root.path().join("jdk"), "25");
        let link = root.path().join(JAVA);
        symlink(&java, &link).unwrap();
        assert_eq!(executable(link.clone(), 21), None);
        assert_eq!(executable(link.clone(), 25).as_ref(), Some(&java));
        fs::set_permissions(java, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(executable(link, 25), None);
    }
}
