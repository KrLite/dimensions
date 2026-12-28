use std::{
    collections::BTreeMap,
    env::consts::{ARCH, OS},
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};

use serde::Deserialize;

use crate::download::{self, Artifact};

pub fn provision(
    cache: &Path,
    major: u32,
    cancel: &AtomicBool,
    progress: &download::Progress<'_>,
) -> Result<PathBuf, String> {
    let (sha1, size) = runtime(major, OS, ARCH)
        .ok_or_else(|| format!("No Mojang Java {major} runtime for {OS}/{ARCH}"))?;
    let java = match OS {
        "macos" => "jre.bundle/Contents/Home/bin/java",
        "windows" => "bin/java.exe",
        _ => "bin/java",
    };
    install(cache, sha1, size, java, cancel, progress)
}

pub(crate) fn runtime(major: u32, os: &str, arch: &str) -> Option<(&'static str, u64)> {
    Some(match (major, os, arch) {
        // Mojang jre-legacy: Linux 8u202, macOS 8u74 and Windows 8u51.
        (8, "linux", "x86_64") => ("c529f68a6febc042e71835a579f44d55a3717c46", 127_111),
        (8, "macos", "x86_64") => ("78e31aa15b3f437f37263351436f63e0a96e0067", 77_882),
        (8, "windows", "x86_64") => ("03828bb8455f3cef94869286a0d941dd16933239", 80_031),
        // Mojang java-runtime-gamma 17.0.21.1-1 (beta shares the three x64 manifests).
        (17, "linux", "x86_64") => ("ba07d8efd2d3dea55def38d6d3baacfa9ce55fd0", 82_705),
        (17, "macos", "x86_64") => ("d66ee8db7a3eca9896de6d1faf3e886a84c42862", 95_728),
        (17, "macos", "aarch64") => ("3f1400d21cf0e5c4ab38e9c884f27101e3dff916", 96_185),
        (17, "windows", "x86_64") => ("5d9c7ff216ad4caeb0da99fb306bc0195d594b6a", 148_608),
        (17, "windows", "aarch64") => ("00acaddd02e7d3799bacabb5e2480929983d20fd", 126_128),
        // Mojang java-runtime-delta 21.0.13.1-1.
        (21, "linux", "x86_64") => ("475a63d02155bf8b4906be25519e16af6fc66775", 83_629),
        (21, "macos", "x86_64") => ("ab569201f20cd84beb4f81c1e2e642e61e45639b", 96_635),
        (21, "macos", "aarch64") => ("f5dc2b849c04bc79319dcc8a71532399805b0b34", 97_091),
        (21, "windows", "x86_64") => ("24da0f69072f1c2a97918923d89e78ff75e0d6d6", 148_566),
        (21, "windows", "aarch64") => ("17bfd8d3dc3438919fea834979af3facf85ca143", 126_087),
        // Mojang java-runtime-epsilon 25.0.5.1-1.
        (25, "linux", "x86_64") => ("1542ae0944a9b62cf4333cb1b70df183f8296953", 88_648),
        (25, "macos", "x86_64") => ("fdbe6928a1424383da964f780f55b8585e39ecad", 100_976),
        (25, "macos", "aarch64") => ("301755f826e8af5019e57e3b64d153b663974026", 101_903),
        (25, "windows", "x86_64") => ("d441e0e6d05f3cb87d3c522fa257734ea3c4260c", 152_710),
        (25, "windows", "aarch64") => ("f2d67b7ee2979a99a7310a9fb262dfb915931b14", 130_231),
        _ => return None,
    })
}

#[derive(Deserialize)]
struct Manifest {
    files: BTreeMap<String, Entry>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum Entry {
    Directory,
    File {
        downloads: Downloads,
        executable: bool,
    },
    #[cfg(unix)]
    Link {
        target: String,
    },
}

#[derive(Deserialize)]
struct Downloads {
    raw: Raw,
}

#[derive(Deserialize)]
struct Raw {
    url: String,
    size: u64,
    sha1: String,
}

impl Raw {
    fn valid(&self) -> bool {
        let object = self
            .url
            .strip_prefix("https://piston-data.mojang.com/v1/objects/")
            .and_then(|s| s.split_once('/'));
        self.sha1.len() == 40
            && self.sha1.bytes().all(|b| b.is_ascii_hexdigit())
            && object.is_some_and(|(hash, name)| {
                hash == self.sha1
                    && !name.is_empty()
                    && !name.ends_with('.')
                    && name.split("%40").all(|part| {
                        part.bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-+@".contains(&b))
                    })
            })
    }
}

fn install(
    cache: &Path,
    sha1: &str,
    size: u64,
    java: &str,
    cancel: &AtomicBool,
    progress: &download::Progress<'_>,
) -> Result<PathBuf, String> {
    let root = Path::new("jvm").join(sha1);
    let manifest = Artifact {
        path: root.join("manifest.json"),
        url: format!("https://piston-meta.mojang.com/v1/packages/{sha1}/manifest.json"),
        size,
        sha1: sha1.into(),
    };
    // The complete budget is unknown until the manifest is verified and parsed.
    let manifest_bytes = AtomicU64::new(0);
    download::fetch(
        cache,
        std::slice::from_ref(&manifest),
        cancel,
        &|_, _, bytes, _| manifest_bytes.store(bytes, Ordering::Relaxed),
    )?;
    let manifest_bytes = manifest_bytes.into_inner();
    let bytes = fs::read(cache.join(manifest.path)).map_err(|e| e.to_string())?;
    let runtime: Manifest = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let home = cache.join(&root);
    if !matches!(
        runtime.files.get(java),
        Some(Entry::File {
            executable: true,
            ..
        })
    ) {
        return Err(format!("Missing Java executable: {java}"));
    }
    runtime.prepare(&home, cancel)?;

    let mut files = Vec::new();
    let mut executables = Vec::new();
    for (name, entry) in runtime.files {
        if let Entry::File {
            downloads: Downloads { raw },
            executable,
        } = entry
        {
            if cfg!(unix) && executable {
                executables.push(files.len());
            }
            files.push(Artifact {
                path: root.join(name),
                url: raw.url,
                size: raw.size,
                sha1: raw.sha1,
            });
        }
    }
    download::fetch(cache, &files, cancel, &|done, total, bytes, left| {
        progress(done + 1, total + 1, manifest_bytes + bytes, left)
    })?;
    #[cfg(unix)]
    for index in executables {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let path = cache.join(&files[index].path);
        let meta = path.symlink_metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() || meta.nlink() != 1 {
            return Err(format!("Unsafe Java executable: {}", path.display()));
        }
        if meta.mode() & 0o7777 != 0o755 {
            fs::set_permissions(path, fs::Permissions::from_mode(0o755))
                .map_err(|e| e.to_string())?;
        }
    }
    Ok(home.join(java))
}

impl Manifest {
    fn prepare(&self, root: &Path, cancel: &AtomicBool) -> Result<(), String> {
        // The macOS Java 8 manifest lists files only. For those, the download
        // cache walks and checks each implicit directory before creating a file.
        let files_only = self.files.values().all(|e| matches!(e, Entry::File { .. }));
        for (name, entry) in &self.files {
            if cancel.load(Ordering::Relaxed) {
                return Err("Cancelled".into());
            }
            let parent = name.rsplit_once('/').map_or("", |(parent, _)| parent);
            if name.eq_ignore_ascii_case("manifest.json")
                || (!files_only
                    && !parent.is_empty()
                    && !matches!(self.files.get(parent), Some(Entry::Directory)))
                || name.split('/').any(|part| {
                    part.is_empty()
                        || part.ends_with('.')
                        || !part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-+@".contains(&b))
                })
            {
                return Err(format!("Invalid Java runtime path: {name}"));
            }
            match entry {
                Entry::File { downloads, .. } => {
                    if !downloads.raw.valid() {
                        return Err(format!("Invalid Java runtime download: {name}"));
                    }
                    continue;
                }
                Entry::Directory => directory(&root.join(name)),
                #[cfg(unix)]
                Entry::Link { target } => {
                    let leaf = name.rsplit('/').next().unwrap();
                    let valid = match (name.as_str(), target.as_str()) {
                        ("bin/ControlPanel", "jcontrol") => {
                            matches!(self.files.get("bin/jcontrol"), Some(Entry::File { .. }))
                        }
                        ("lib/amd64/server/libjsig.so", "../libjsig.so") => {
                            matches!(
                                self.files.get("lib/amd64/libjsig.so"),
                                Some(Entry::File { .. })
                            )
                        }
                        ("man/ja", "ja_JP.UTF-8") => {
                            matches!(self.files.get("man/ja_JP.UTF-8"), Some(Entry::Directory))
                        }
                        _ => {
                            target.strip_prefix("../java.base/") == Some(leaf)
                                && parent.rsplit_once('/').is_some_and(|(base, _)| {
                                    matches!(
                                        self.files.get(&format!("{base}/java.base/{leaf}")),
                                        Some(Entry::File { .. })
                                    )
                                })
                        }
                    };
                    if !valid {
                        return Err(format!("Invalid Java runtime link: {name} -> {target}"));
                    }
                    let path = root.join(name);
                    match fs::read_link(&path) {
                        Ok(actual) if actual.as_os_str() == target.as_str() => Ok(()),
                        Ok(_) => return Err(format!("Unexpected Java runtime link: {name}")),
                        Err(e) if e.kind() == io::ErrorKind::NotFound => {
                            std::os::unix::fs::symlink(target, path)
                        }
                        Err(e) => Err(e),
                    }
                }
            }
            .map_err(|e| format!("Cannot prepare Java runtime {name}: {e}"))?;
        }
        Ok(())
    }
}

fn directory(path: &Path) -> io::Result<()> {
    match fs::create_dir(path) {
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {
            let meta = path.symlink_metadata()?;
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                if meta.file_attributes() & 0x400 != 0 {
                    return Err(e); // FILE_ATTRIBUTE_REPARSE_POINT
                }
            }
            if !meta.is_dir() {
                return Err(e);
            }
            Ok(())
        }
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha1::{Digest, Sha1};

    #[test]
    fn runtime_cache_keys_are_distinct_across_majors_and_platforms() {
        let mut keys = std::collections::HashSet::new();
        for major in [8, 17, 21, 25] {
            for (os, arch) in [
                ("linux", "x86_64"),
                ("macos", "x86_64"),
                ("macos", "aarch64"),
                ("windows", "x86_64"),
                ("windows", "aarch64"),
            ] {
                if major == 8 && arch == "aarch64" {
                    assert!(runtime(major, os, arch).is_none());
                } else {
                    let (hash, _) = runtime(major, os, arch).unwrap();
                    assert!(keys.insert(hash));
                }
            }
            assert!(runtime(major, "linux", "aarch64").is_none());
        }
        assert!(runtime(16, "macos", "x86_64").is_none());
    }

    #[test]
    fn cached_runtime_restores_directories_and_execute_permissions() {
        let cache = tempfile::tempdir().unwrap();
        let manifest = br#"{"files":{
            "bin":{"type":"directory"}, "empty":{"type":"directory"},
            "bin/java":{"type":"file","executable":true,"downloads":{"raw":{
                "url":"https://piston-data.mojang.com/v1/objects/a9993e364706816aba3e25717850c26c9cd0d89d/java",
                "size":3,"sha1":"a9993e364706816aba3e25717850c26c9cd0d89d"}}}
        }}"#;
        let hash = format!("{:x}", Sha1::digest(manifest));
        let root = cache.path().join("jvm").join(&hash);
        let java = root.join("bin/java");
        fs::create_dir_all(root.join("bin")).unwrap();
        fs::write(root.join("manifest.json"), manifest).unwrap();
        fs::write(&java, b"abc").unwrap();
        let run = || {
            let reports = std::sync::Mutex::new(Vec::new());
            let result = install(
                cache.path(),
                &hash,
                manifest.len() as u64,
                "bin/java",
                &AtomicBool::new(false),
                &|n, t, bytes, left| reports.lock().unwrap().push((n, t, bytes, left)),
            );
            assert_eq!(reports.into_inner().unwrap(), [(2, 2, 0, 0)]);
            result
        };
        assert_eq!(run().unwrap(), java);
        assert!(root.join("empty").is_dir());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&java, fs::Permissions::from_mode(0o600)).unwrap();
            assert_eq!(run().unwrap(), java);
            assert_ne!(java.metadata().unwrap().permissions().mode() & 0o100, 0);
        }
    }

    #[test]
    fn file_only_legacy_runtime_checks_every_path_segment_and_object_pin() {
        let root = tempfile::tempdir().unwrap();
        let file = r#"{"type":"file","executable":false,"downloads":{"raw":{
            "url":"https://piston-data.mojang.com/v1/objects/a9993e364706816aba3e25717850c26c9cd0d89d/splash%402x.gif",
            "size":3,"sha1":"a9993e364706816aba3e25717850c26c9cd0d89d"}}}"#;
        let prepare = |name: &str, entry: &str| {
            let manifest = Manifest {
                files: BTreeMap::from([(name.into(), serde_json::from_str(entry).unwrap())]),
            };
            manifest.prepare(root.path(), &AtomicBool::new(false))
        };
        let path = "jre.bundle/Contents/Home/lib/deploy/splash@2x.gif";
        prepare(path, file).unwrap();
        for name in ["../lib/x", "bin/../x", "lib//x", "manifest.json"] {
            assert!(prepare(name, file).is_err());
        }
        for invalid in [
            file.replace("piston-data.mojang.com", "example.org"),
            file.replace("objects/a999", "objects/b999"),
            file.replace("splash%40", "../"),
        ] {
            assert!(prepare(path, &invalid).is_err());
        }
    }

    #[test]
    fn rejects_paths_outside_the_runtime() {
        let cache = tempfile::tempdir().unwrap();
        let root = cache.path().join("runtime");
        fs::create_dir(&root).unwrap();
        for name in ["..", "../escape", "..\\escape", "C:escape", "/escape"] {
            let manifest = Manifest {
                files: BTreeMap::from([(name.into(), Entry::Directory)]),
            };
            assert!(manifest.prepare(&root, &AtomicBool::new(false)).is_err());
        }
        assert!(!cache.path().join("escape").exists());
    }

    #[cfg(unix)]
    #[test]
    fn links_only_target_manifest_files_and_never_redirect_directories() {
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let mut manifest: Manifest = serde_json::from_str(
            r#"{"files":{
                "legal":{"type":"directory"}, "legal/java.base":{"type":"directory"},
                "legal/java.base/LICENSE":{"type":"file","executable":false,"downloads":{
                    "raw":{"url":"https://piston-data.mojang.com/v1/objects/a9993e364706816aba3e25717850c26c9cd0d89d/LICENSE",
                        "size":3,"sha1":"a9993e364706816aba3e25717850c26c9cd0d89d"}}},
                "legal/jdk.zipfs":{"type":"directory"},
                "legal/jdk.zipfs/LICENSE":{"type":"link","target":"../java.base/LICENSE"},
                "man":{"type":"directory"}, "man/ja_JP.UTF-8":{"type":"directory"},
                "man/ja":{"type":"link","target":"ja_JP.UTF-8"}
            }}"#,
        )
        .unwrap();
        let cancel = AtomicBool::new(false);
        manifest.prepare(root.path(), &cancel).unwrap();
        fs::write(root.path().join("legal/java.base/LICENSE"), b"license").unwrap();
        manifest.prepare(root.path(), &cancel).unwrap();
        assert!(root.path().join("man/ja").is_dir());
        let link = "legal/jdk.zipfs/LICENSE";
        assert_eq!(fs::read(root.path().join(link)).unwrap(), b"license");
        fs::remove_file(root.path().join(link)).unwrap();
        manifest.files.insert(
            link.into(),
            Entry::Link {
                target: "../../../escape".into(),
            },
        );
        assert!(manifest.prepare(root.path(), &cancel).is_err());
        let cache = tempfile::tempdir().unwrap();
        std::os::unix::fs::symlink(outside.path(), cache.path().join("legal")).unwrap();
        assert!(manifest.prepare(cache.path(), &cancel).is_err());
        assert!(!outside.path().join("java.base").exists());
    }
}
