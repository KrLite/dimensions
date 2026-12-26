use std::{
    env::{
        self,
        consts::{ARCH, OS},
    },
    fs,
    path::{Path, PathBuf},
};

const RUNTIME: &str = "java/java-runtime-epsilon";
const JAVA: &str = if cfg!(windows) { "java.exe" } else { "java" };

pub fn discover(cache: &Path) -> Result<PathBuf, String> {
    let runtime = cache.join(RUNTIME);
    from_installation(&runtime)
        .or_else(|| env::var_os("JAVA_HOME").filter(|p| !p.is_empty()).and_then(|p| {
            from_installation(Path::new(&p))
        }))
        .or_else(installed)
        .or_else(|| {
            env::split_paths(&env::var_os("PATH")?)
                .filter(|dir| !dir.as_os_str().is_empty())
                .find_map(|dir| executable(dir.join(JAVA)))
        })
        .ok_or_else(|| format!(
            "Java 25 for {OS} ({ARCH}) not found. Install a matching JDK 25 and set JAVA_HOME to its home directory, or place the runtime in {}.",
            runtime.display()
        ))
}

fn installed() -> Option<PathBuf> {
    let data = dirs::data_dir();
    let local = dirs::data_local_dir().filter(|path| Some(path) != data.as_ref());
    for data in data.into_iter().chain(local) {
        let root = data.join("FjordLauncher/java");
        if let Some(java) = in_directory(&root) {
            return Some(java);
        }
        // Mojang's platform-specific layout repeats the runtime name below the platform.
        let runtime = root.join("java-runtime-epsilon");
        if let Some(java) = children(&runtime)
            .find_map(|platform| from_installation(&platform.join("java-runtime-epsilon")))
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
            if let Some(java) = in_directory(&home.join(dir)) {
                return Some(java);
            }
        }
    }

    #[cfg(target_os = "macos")]
    {
        for prefix in ["/opt/homebrew/opt", "/usr/local/opt"] {
            for formula in ["openjdk@25", "openjdk"] {
                if let Some(java) = from_installation(&Path::new(prefix).join(formula)) {
                    return Some(java);
                }
            }
        }
        in_directory(Path::new("/Library/Java/JavaVirtualMachines"))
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
        .find_map(|vendor| in_directory(&root.join(vendor)))
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        ["/usr/lib/jvm", "/usr/java", "/opt/java"]
            .into_iter()
            .find_map(|dir| in_directory(Path::new(dir)))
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

fn in_directory(root: &Path) -> Option<PathBuf> {
    children(root).find_map(|path| from_installation(&path))
}

fn from_installation(root: &Path) -> Option<PathBuf> {
    ["jre.bundle/Contents/Home/bin", "bin", "Contents/Home/bin"]
        .into_iter()
        .find_map(|bin| executable(root.join(bin).join(JAVA)))
}

fn executable(path: PathBuf) -> Option<PathBuf> {
    // Resolve PATH shims such as /usr/bin/java -> /etc/alternatives/java first.
    let path = path.canonicalize().ok()?;
    if cfg!(target_os = "macos") && path == Path::new("/usr/bin/java") {
        return None;
    }
    let metadata = path.metadata().ok()?;
    if !metadata.is_file() {
        return None;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if metadata.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    let release = fs::read_to_string(path.parent()?.parent()?.join("release")).ok()?;
    compatible(&release, OS, ARCH).then_some(path)
}

fn compatible(release: &str, os: &str, arch: &str) -> bool {
    let field = |key: &str| {
        release.lines().find_map(|line| {
            let (name, value) = line.split_once('=')?;
            (name == key).then(|| value.trim().trim_matches('"'))
        })
    };
    let Some(version) = field("JAVA_VERSION") else {
        return false;
    };
    let Some(name) = field("OS_NAME") else {
        return false;
    };
    let Some(cpu) = field("OS_ARCH") else {
        return false;
    };
    version.split(['.', '-', '+']).next() == Some("25")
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
    fn cache_prefers_bundle_then_falls_back_to_flat_runtime() {
        let cache = tempfile::tempdir().unwrap();
        let root = cache.path().join(RUNTIME);
        let flat = install(&root, "25");
        let bundle = install(&root.join("jre.bundle/Contents/Home"), "25.0.1");
        assert_eq!(discover(cache.path()).unwrap(), bundle);
        fs::remove_file(bundle).unwrap();
        assert_eq!(discover(cache.path()).unwrap(), flat);
    }

    #[test]
    fn requires_matching_release_metadata() {
        let mac = "JAVA_VERSION=\"25.0.2\"\nOS_NAME=\"Darwin\"\nOS_ARCH=\"arm64\"";
        assert!(compatible(mac, "macos", "aarch64"));
        assert!(!compatible(mac, "macos", "x86_64"));
        assert!(!compatible(mac, "linux", "aarch64"));
        assert!(!compatible("JAVA_VERSION=25", "linux", "x86_64"));
        let linux = "OS_ARCH=amd64\nOS_NAME=Linux\nJAVA_VERSION=25";
        assert!(compatible(linux, "linux", "x86_64"));
        assert!(!compatible(&format!("{linux}0"), "linux", "x86_64"));
    }

    #[test]
    fn skips_incompatible_installations() {
        let root = tempfile::tempdir().unwrap();
        install(&root.path().join("jdk-21"), "21.0.8");
        let java = install(&root.path().join("jdk-25.jdk/Contents/Home"), "25");
        assert_eq!(in_directory(root.path()), Some(java));
    }

    #[cfg(unix)]
    #[test]
    fn follows_path_links_but_requires_execute_permission() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = tempfile::tempdir().unwrap();
        let java = install(&root.path().join("jdk"), "25");
        let link = root.path().join(JAVA);
        symlink(&java, &link).unwrap();
        assert_eq!(executable(link.clone()).as_ref(), Some(&java));
        fs::set_permissions(java, fs::Permissions::from_mode(0o644)).unwrap();
        assert_eq!(executable(link), None);
    }
}
