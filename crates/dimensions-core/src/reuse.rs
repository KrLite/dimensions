use crate::{download::Artifact, fabric, manifest};
use sha1::{Digest, Sha1};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read, Write},
    path::{Path, PathBuf, is_separator},
};
use tempfile::NamedTempFile;

pub fn reuse(root: &Path, launcher: &Path, version: &str, fabric: bool) -> Result<u32, String> {
    let pin = manifest::version(version)?;
    import(root, launcher, version, fabric, &pin).map_err(|e| e.to_string())
}

fn import(
    root: &Path,
    launcher: &Path,
    version: &str,
    fabric: bool,
    pin: &Artifact,
) -> io::Result<u32> {
    let launcher = directory(launcher, false)?.canonicalize()?;
    let overlap = || io::Error::other("Launcher and runtime directories overlap");
    let root = match directory(root, false) {
        Ok(path) => path.canonicalize()?,
        Err(e) if e.kind() == ErrorKind::NotFound => {
            let path = std::path::absolute(root)?;
            let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
                return Err(e);
            };
            parent.canonicalize()?.join(name)
        }
        Err(e) => return Err(e),
    };
    if root.starts_with(&launcher) {
        return Err(overlap());
    }
    directory(&root, true)?;
    let runtime = directory(&root.join("runtime"), true)?.canonicalize()?;
    if launcher.starts_with(&runtime) {
        return Err(overlap());
    }
    let mut cache = Cache {
        launcher: &launcher,
        runtime: &runtime,
        copied: 0,
        buffer: [0; 64 * 1024],
    };
    let index = if let Some(bytes) = cache.json(pin)? {
        let (index, classpath) = manifest::parse(version, &bytes).map_err(io::Error::other)?;
        for file in classpath {
            // Prism stores the client as a Maven artifact rather than in versions/.
            let client = file.path.starts_with("versions").then(|| {
                PathBuf::from(format!(
                    "libraries/com/mojang/minecraft/{version}/minecraft-{version}-client.jar"
                ))
            });
            cache.copy(&file, client.as_deref())?;
        }
        cache.json(&index)?
    } else {
        // Without a version pin the index is only a list of content-addressed hints.
        // Never publish it or use launcher metadata to select executable code.
        let release = manifest::release(version).map_err(io::Error::other)?;
        let path = PathBuf::from(format!("assets/indexes/{}.json", release.index));
        match read_json(&launcher, &path, None)? {
            Some(bytes) => Some(bytes),
            None => read_json(&runtime, &path, None)?,
        }
    };
    if let Some(bytes) = index {
        for file in manifest::assets(&bytes).map_err(io::Error::other)? {
            cache.copy(&file, None)?;
        }
    }
    if fabric {
        for file in fabric::libraries(version).map_err(io::Error::other)? {
            // Unobfuscated releases can share Fabric's 0.0.0 intermediary artifact.
            let alternate = file
                .url
                .strip_prefix("https://maven.fabricmc.net/")
                .filter(|path| !file.path.ends_with(path))
                .map(|path| Path::new("libraries").join(path));
            cache.copy(&file, alternate.as_deref())?;
        }
    }
    Ok(cache.copied)
}

struct Cache<'a> {
    launcher: &'a Path,
    runtime: &'a Path,
    copied: u32,
    buffer: [u8; 64 * 1024],
}

impl Cache<'_> {
    fn json(&mut self, pin: &Artifact) -> io::Result<Option<Vec<u8>>> {
        if let Some(bytes) = read_json(self.runtime, &pin.path, Some(pin))? {
            return Ok(Some(bytes));
        }
        let bytes = read_json(self.launcher, &pin.path, Some(pin))?;
        if let Some(bytes) = &bytes {
            let target = checked_path(self.runtime, &pin.path, true)?;
            let mut temp = NamedTempFile::new_in(target.parent().unwrap())?;
            temp.write_all(bytes)?;
            temp.persist(target).map_err(|e| e.error)?;
            self.copied += 1;
        }
        Ok(bytes)
    }

    fn copy(&mut self, pin: &Artifact, alternate: Option<&Path>) -> io::Result<()> {
        if let Some(file) = open(self.runtime, &pin.path, Some(pin.size))?
            && verify(file, pin, io::sink(), &mut self.buffer)?
        {
            return Ok(());
        }
        for source in std::iter::once(pin.path.as_path()).chain(alternate) {
            let Some(file) = open(self.launcher, source, Some(pin.size))? else {
                continue;
            };
            let target = checked_path(self.runtime, &pin.path, true)?;
            let mut temp = NamedTempFile::new_in(target.parent().unwrap())?;
            if verify(file, pin, &mut temp, &mut self.buffer)? {
                temp.persist(target).map_err(|e| e.error)?;
                self.copied += 1;
                break;
            }
        }
        Ok(())
    }
}

fn verify(
    mut file: File,
    pin: &Artifact,
    mut output: impl Write,
    buffer: &mut [u8],
) -> io::Result<bool> {
    let mut hash = Sha1::new();
    let mut remaining = pin.size;
    loop {
        let n = file.read(buffer)?;
        if n == 0 {
            return Ok(remaining == 0 && matches_hash(hash, pin));
        }
        if n as u64 > remaining {
            return Ok(false);
        }
        remaining -= n as u64;
        hash.update(&buffer[..n]);
        output.write_all(&buffer[..n])?;
    }
}

fn matches_hash(hash: Sha1, pin: &Artifact) -> bool {
    pin.sha1
        .eq_ignore_ascii_case(&format!("{:x}", hash.finalize()))
}

fn read_json(base: &Path, path: &Path, pin: Option<&Artifact>) -> io::Result<Option<Vec<u8>>> {
    const LIMIT: u64 = 16 * 1024 * 1024;
    let Some(file) = open(base, path, pin.map(|p| p.size))? else {
        return Ok(None);
    };
    let limit = pin.map_or(LIMIT, |p| p.size);
    let mut bytes = Vec::new();
    let size = file.take(limit + 1).read_to_end(&mut bytes)? as u64;
    if size > limit
        || pin.is_some_and(|p| size != p.size || !matches_hash(Sha1::new_with_prefix(&bytes), p))
    {
        return Ok(None);
    }
    Ok(Some(bytes))
}

fn metadata(path: &Path) -> io::Result<fs::Metadata> {
    let meta = path.symlink_metadata()?;
    #[cfg(windows)]
    let linked = std::os::windows::fs::MetadataExt::file_attributes(&meta) & 0x400 != 0;
    #[cfg(not(windows))]
    let linked = meta.is_symlink();
    #[cfg(unix)]
    let linked = linked || (meta.is_file() && std::os::unix::fs::MetadataExt::nlink(&meta) != 1);
    if linked {
        return Err(io::Error::other(format!(
            "Unexpected link: {}",
            path.display()
        )));
    }
    Ok(meta)
}

fn directory(path: &Path, create: bool) -> io::Result<&Path> {
    match metadata(path) {
        Ok(meta) if meta.is_dir() => (),
        Ok(_) => return Err(io::Error::other("Not a resource directory")),
        Err(e) if create && e.kind() == ErrorKind::NotFound => fs::create_dir(path)?,
        Err(e) => return Err(e),
    }
    Ok(path)
}

fn checked_path(base: &Path, relative: &Path, create: bool) -> io::Result<PathBuf> {
    let shared = relative.starts_with("libraries")
        || relative.starts_with("versions")
        || relative.starts_with("assets/indexes")
        || relative.starts_with("assets/objects");
    if !shared
        || !relative.to_str().is_some_and(|name| {
            name.split(is_separator).all(|part| {
                !part.is_empty()
                    && !part.ends_with('.')
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b".-_+".contains(&b))
            })
        })
    {
        return Err(io::Error::other("Invalid resource path"));
    }
    let mut path = PathBuf::with_capacity(base.as_os_str().len() + 1 + relative.as_os_str().len());
    path.push(base);
    for part in relative {
        directory(&path, create)?;
        path.push(part);
    }
    Ok(path)
}

fn open(base: &Path, relative: &Path, size: Option<u64>) -> io::Result<Option<File>> {
    let lookup = || {
        let path = checked_path(base, relative, false)?;
        let meta = metadata(&path)?;
        if !meta.is_file() {
            return Err(io::Error::other("Not a regular resource file"));
        }
        if size.is_some_and(|size| size != meta.len()) {
            return Ok(None);
        }
        File::open(path).map(Some)
    };
    match lookup() {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
        result => result,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const VERSION: &str = "26.3";
    const INDEX: &str = "assets/indexes/34.json";
    const HASH: &str = "a9993e364706816aba3e25717850c26c9cd0d89d";
    const OBJECT: &str = "assets/objects/a9/a9993e364706816aba3e25717850c26c9cd0d89d";

    fn put(base: &Path, path: &str, data: impl AsRef<[u8]>) {
        let file = base.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, data).unwrap();
    }

    fn index() -> String {
        json!({"objects": {
            "../../escape": {"hash": HASH, "size": 3},
            "alias": {"hash": HASH.to_uppercase(), "size": 3}
        }})
        .to_string()
    }

    #[test]
    fn unpinned_index_only_supplies_verified_objects_for_its_release() {
        let root = tempfile::tempdir().unwrap();
        let launcher = tempfile::tempdir().unwrap();
        let (root, launcher) = (root.path(), launcher.path());
        let runtime = root.join("runtime");
        let target = runtime.join(OBJECT);
        let pin = manifest::version(VERSION).unwrap();
        put(launcher, INDEX, index());
        put(launcher, OBJECT, b"abc");
        put(
            launcher,
            pin.path.to_str().unwrap(),
            vec![0; pin.size as usize],
        );
        assert_eq!(reuse(root, launcher, "26.4.1", false).unwrap(), 0);
        assert_eq!(reuse(root, launcher, VERSION, true).unwrap(), 1);
        assert_eq!(fs::read(&target).unwrap(), b"abc");
        assert!(!runtime.join(INDEX).exists());
        assert!(!runtime.join(pin.path).exists());
        assert!(!root.join("escape").exists());
        assert_eq!(reuse(root, launcher, VERSION, false).unwrap(), 0);

        for corrupt in [b"bad".as_slice(), b"too long"] {
            fs::write(&target, corrupt).unwrap();
            assert_eq!(fs::read(launcher.join(OBJECT)).unwrap(), b"abc");
            assert_eq!(reuse(root, launcher, VERSION, false).unwrap(), 1);
            assert_eq!(fs::read(&target).unwrap(), b"abc");
        }
        fs::write(&target, b"old").unwrap();
        for corrupt in [b"bad".as_slice(), b"ab"] {
            put(launcher, OBJECT, corrupt);
            assert_eq!(reuse(root, launcher, VERSION, false).unwrap(), 0);
            assert_eq!(fs::read(&target).unwrap(), b"old");
        }
    }

    #[test]
    fn pinned_metadata_selects_libraries_client_and_exact_index() {
        let root = tempfile::tempdir().unwrap();
        let launcher = tempfile::tempdir().unwrap();
        let (root, launcher) = (root.path(), launcher.path());
        let runtime = root.join("runtime");
        let index = index();
        let hash = format!("{:x}", Sha1::digest(index.as_bytes()));
        let json = json!({
            "id": VERSION, "mainClass": "net.minecraft.client.main.Main",
            "javaVersion": {"majorVersion": 25, "component": "java-runtime-epsilon"},
            "assetIndex": {"id": "34", "sha1": hash, "size": index.len(),
                "url": format!("https://piston-meta.mojang.com/v1/packages/{hash}/34.json")},
            "downloads": {"client": {"sha1": HASH, "size": 3,
                "url": format!("https://piston-data.mojang.com/v1/objects/{HASH}/client.jar")}},
            "libraries": [{"name": "g:m:1", "downloads": {"artifact": {
                "path": "g/m/1/m-1.jar", "url": "https://libraries.minecraft.net/g/m/1/m-1.jar",
                "sha1": HASH, "size": 3
            }}}]
        })
        .to_string();
        let mut pin = manifest::version(VERSION).unwrap();
        pin.size = json.len() as u64;
        pin.sha1 = format!("{:x}", Sha1::digest(json.as_bytes()));
        put(launcher, pin.path.to_str().unwrap(), &json);
        put(launcher, INDEX, index.replace("alias", "other"));
        put(launcher, OBJECT, b"abc");
        put(launcher, "libraries/g/m/1/m-1.jar", b"abc");
        put(
            launcher,
            "libraries/com/mojang/minecraft/26.3/minecraft-26.3-client.jar",
            b"abc",
        );
        let run = || import(root, launcher, VERSION, false, &pin).unwrap();
        assert_eq!(run(), 3);
        for path in ["libraries/g/m/1/m-1.jar", "versions/26.3/26.3.jar"] {
            assert_eq!(fs::read(runtime.join(path)).unwrap(), b"abc");
        }
        assert!(!runtime.join(INDEX).exists());
        assert!(!runtime.join(OBJECT).exists());
        fs::remove_file(launcher.join(&pin.path)).unwrap();
        put(launcher, INDEX, &index);
        assert_eq!(run(), 2);
        assert_eq!(fs::read_to_string(runtime.join(INDEX)).unwrap(), index);
        assert_eq!(fs::read(runtime.join(OBJECT)).unwrap(), b"abc");
        assert_eq!(run(), 0);
    }

    #[test]
    fn rejects_invalid_hashes_paths_and_overlapping_directories() {
        let root = tempfile::tempdir().unwrap();
        let launcher = tempfile::tempdir().unwrap();
        let (root, launcher) = (root.path(), launcher.path());
        put(launcher, INDEX, index().replace(HASH, "../escape"));
        assert!(reuse(root, launcher, VERSION, false).is_err());
        assert!(reuse(root, launcher, "../26.3", false).is_err());
        for path in [
            "../outside",
            "libraries/../outside",
            "/absolute",
            "C:\\foo",
            "java/bin/java",
        ] {
            assert!(checked_path(root, Path::new(path), true).is_err());
        }
        let nested = launcher.join("nested");
        assert!(reuse(&nested, launcher, VERSION, false).is_err());
        assert!(!nested.exists());
        assert!(reuse(root, &root.join("runtime"), VERSION, false).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn rejects_linked_inputs_and_never_writes_through_runtime_links() {
        use std::os::unix::fs::symlink;

        let root = tempfile::tempdir().unwrap();
        let launcher = tempfile::tempdir().unwrap();
        let (root, launcher) = (root.path(), launcher.path());
        let runtime = root.join("runtime");
        let run = || reuse(root, launcher, VERSION, false);
        put(launcher, INDEX, index());
        put(launcher, OBJECT, b"abc");
        let alias = launcher.join("alias");
        fs::hard_link(launcher.join(OBJECT), &alias).unwrap();
        assert!(run().is_err());
        assert!(!runtime.join(OBJECT).exists());
        fs::remove_file(alias).unwrap();
        symlink(launcher.join("assets"), runtime.join("assets")).unwrap();
        assert!(run().is_err());
        assert_eq!(fs::read(launcher.join(OBJECT)).unwrap(), b"abc");
        fs::remove_file(runtime.join("assets")).unwrap();
        let source = launcher.join(OBJECT);
        fs::remove_file(&source).unwrap();
        put(launcher, "outside", b"abc");
        symlink(launcher.join("outside"), source).unwrap();
        assert!(run().is_err());
        assert!(!runtime.join(OBJECT).exists());
    }
}
