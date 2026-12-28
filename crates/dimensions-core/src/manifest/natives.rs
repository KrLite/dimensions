use super::{Artifact, Library, Platform, cache};
use sha1::{Digest, Sha1};
use std::{
    fs::{self, File},
    io::{self, Cursor, Read},
    path::Path,
};
use zip::ZipArchive;

pub(super) const MAX_JAR: u64 = 4 * 1024 * 1024;
const MAX_EXPANDED: u64 = 32 * 1024 * 1024;

const LWJGL: [&str; 7] = [
    "org.lwjgl:lwjgl",
    "org.lwjgl:lwjgl-glfw",
    "org.lwjgl:lwjgl-jemalloc",
    "org.lwjgl:lwjgl-openal",
    "org.lwjgl:lwjgl-opengl",
    "org.lwjgl:lwjgl-stb",
    "org.lwjgl:lwjgl-tinyfd",
];

pub(super) fn validate(
    id: &str,
    libraries: &[Library],
    platform: &Platform,
    legacy: bool,
) -> Result<(), String> {
    let modules = if id.starts_with("1.13") || id.starts_with("1.14") {
        &LWJGL[..6]
    } else {
        &LWJGL[..]
    };
    let speech = legacy.then_some(if platform.os == "osx" {
        "ca.weblite:java-objc-bridge"
    } else {
        "com.mojang:text2speech"
    });
    let invalid = || {
        format!(
            "Missing or inconsistent Minecraft {id} natives for {}",
            platform.native
        )
    };
    for module in modules.iter().copied().chain(speech) {
        let mut jars = libraries.iter().filter(|lib| {
            lib.natives.is_empty() && lib.name.rsplit_once(':').is_some_and(|(m, _)| m == module)
        });
        let jar = jars.next().ok_or_else(invalid)?;
        if jars.next().is_some() {
            return Err(invalid());
        }
        let mut natives = libraries.iter().filter(|lib| {
            if legacy {
                lib.name == jar.name && lib.natives.contains_key(platform.os)
            } else {
                lib.name.rsplit_once(':') == Some((jar.name.as_str(), platform.native))
            }
        });
        let native = natives.next().ok_or_else(invalid)?;
        if natives.next().is_some()
            || (legacy
                && (jar.downloads.artifact.sha1 != native.downloads.artifact.sha1
                    || jar.downloads.artifact.size != native.downloads.artifact.size))
        {
            return Err(invalid());
        }
    }
    if legacy
        && libraries
            .iter()
            .filter(|lib| lib.natives.contains_key(platform.os))
            .count()
            != modules.len() + 1
    {
        return Err(invalid());
    }
    Ok(())
}

/// `dest` must be a new directory below the launcher's private per-launch temp directory.
pub fn extract_natives(cache: &Path, natives: &[Artifact], dest: &Path) -> Result<(), String> {
    extract_for(cache, natives, dest, &Platform::host()?)
}

fn extract_for(
    cache: &Path,
    natives: &[Artifact],
    dest: &Path,
    platform: &Platform,
) -> Result<(), String> {
    if natives.is_empty() {
        return Ok(());
    }
    if platform.arm {
        return Err("Legacy native libraries require x86_64".into());
    }
    cache::directory(dest.parent().ok_or("Invalid native directory")?, false)
        .and_then(|_| fs::create_dir(dest))
        .map_err(|e| format!("Cannot create native directory: {e}"))?;
    let mut remaining = MAX_EXPANDED;
    for file in natives {
        if let Err(e) = extract(cache, file, dest, platform, &mut remaining) {
            let _ = fs::remove_dir_all(dest);
            return Err(format!(
                "Invalid native library {}: {e}",
                file.path.display()
            ));
        }
    }
    Ok(())
}

fn extract(
    cache: &Path,
    file: &Artifact,
    dest: &Path,
    platform: &Platform,
    remaining: &mut u64,
) -> io::Result<()> {
    let path = file
        .url
        .strip_prefix("https://libraries.minecraft.net/")
        .ok_or_else(|| io::Error::other("Untrusted native source"))?;
    let classifier = path
        .strip_suffix(".jar")
        .and_then(|s| s.rsplit_once("-natives-"));
    if file.path.strip_prefix("libraries").ok() != Some(Path::new(path))
        || !(1..=MAX_JAR).contains(&file.size)
        || !classifier.is_some_and(|(_, suffix)| {
            platform.native.strip_prefix("natives-") == Some(suffix)
                || (platform.os == "osx" && suffix == "osx")
        })
    {
        return Err(io::Error::other("Invalid native archive pin"));
    }
    // Use the exact bytes that were hashed, not a second open of a mutable cache path.
    let bytes = cache::read(cache, &file.path, file.size)?
        .ok_or_else(|| io::Error::other("Missing native archive"))?;
    if bytes.len() as u64 != file.size
        || !file
            .sha1
            .eq_ignore_ascii_case(&format!("{:x}", Sha1::digest(&bytes)))
    {
        return Err(io::Error::other("Size or SHA-1 mismatch"));
    }
    let extension = match platform.os {
        "osx" => "dylib",
        "windows" => "dll",
        _ => "so",
    };
    unpack(&bytes, dest, extension, remaining)
}

fn unpack(bytes: &[u8], dest: &Path, extension: &str, remaining: &mut u64) -> io::Result<()> {
    // These small JARs are single-disk ZIPs without comments. Check the original
    // count because zip merges duplicate central-directory names.
    let end = &bytes[bytes.len().saturating_sub(22)..];
    if end.len() != 22 || !end.starts_with(b"PK\x05\x06\0\0\0\0") || end[20..] != [0, 0] {
        return Err(io::Error::other("Invalid native ZIP directory"));
    }
    let count = u16::from_le_bytes([end[10], end[11]]) as usize;
    if !(1..=128).contains(&count) || end[8..10] != end[10..12] {
        return Err(io::Error::other("Invalid native ZIP entry count"));
    }
    let mut archive = ZipArchive::new(Cursor::new(bytes))?;
    if archive.len() != count {
        return Err(io::Error::other("Duplicate native ZIP entries"));
    }
    let mut found = false;
    for i in 0..count {
        let entry = archive.by_index(i)?;
        let name = entry.name();
        let local = bytes
            .get(entry.header_start() as usize..)
            .unwrap_or_default();
        let kind = entry.unix_mode().unwrap_or(0) & 0o170000;
        let expected = if entry.is_dir() { 0o040000 } else { 0o100000 };
        let size = entry.size();
        if local.len() < 30
            || !local.starts_with(b"PK\x03\x04")
            || u16::from_le_bytes([local[26], local[27]]) as usize != name.len()
            || local.get(30..30 + name.len()) != Some(name.as_bytes())
            || name.as_bytes() != entry.name_raw()
            || name.len() > 255
            || name
                .strip_suffix('/')
                .unwrap_or(name)
                .split('/')
                .any(|part| {
                    part.is_empty()
                        || part.ends_with('.')
                        || !part
                            .bytes()
                            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                })
            || (kind != 0 && kind != expected)
            || (entry.is_dir() && size != 0)
            || size > *remaining
        {
            return Err(io::Error::other("Invalid or oversized native ZIP entry"));
        }
        *remaining -= size;
        if name.starts_with("META-INF/") || name.ends_with(".git") || name.ends_with(".sha1") {
            continue;
        }
        let Some((stem, ext)) = name.split_once('.') else {
            return Err(io::Error::other("Unexpected native filename"));
        };
        if ext != extension
            || name.contains('/')
            || stem.is_empty()
            || size == 0
            || (extension == "dll" && windows_device(stem))
        {
            return Err(io::Error::other("Unexpected native filename"));
        }
        let mut output = File::create_new(dest.join(name))?;
        if io::copy(&mut entry.take(size + 1), &mut output)? != size {
            return Err(io::Error::other("Invalid native library size"));
        }
        found = true;
    }
    if !found {
        return Err(io::Error::other("No native library in classifier archive"));
    }
    Ok(())
}

fn windows_device(stem: &str) -> bool {
    ["con", "prn", "aux", "nul"]
        .iter()
        .any(|s| stem.eq_ignore_ascii_case(s))
        || (stem.len() == 4
            && stem.as_bytes()[3].is_ascii_digit()
            && (stem[..3].eq_ignore_ascii_case("com") || stem[..3].eq_ignore_ascii_case("lpt")))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    fn jar(names: &[&str], link: bool) -> Vec<u8> {
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        for name in names {
            let options = SimpleFileOptions::default();
            if link {
                zip.add_symlink(*name, "../outside", options).unwrap();
            } else {
                zip.start_file(*name, options).unwrap();
                zip.write_all(b"library").unwrap();
            }
        }
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn extracts_only_verified_libraries_into_a_fresh_directory() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("natives");
        let platform = Platform::new("macos", "x86_64").unwrap();
        let name = "liblwjgl.dylib";
        let bytes = jar(&["META-INF/MANIFEST.MF", "lwjgl.sha1", name], false);
        let relative = "org/lwjgl/lwjgl/3.2.1/lwjgl-3.2.1-natives-macos.jar";
        let mut file = Artifact {
            path: Path::new("libraries").join(relative),
            url: format!("https://libraries.minecraft.net/{relative}"),
            size: bytes.len() as u64,
            sha1: format!("{:x}", Sha1::digest(&bytes)),
        };
        cache::write(tmp.path(), &file.path, &bytes).unwrap();
        let arm = Platform::new("macos", "aarch64").unwrap();
        assert!(extract_for(tmp.path(), std::slice::from_ref(&file), &dest, &arm).is_err());
        let run = |files: &[Artifact]| extract_for(tmp.path(), files, &dest, &platform);
        run(&[]).unwrap();
        assert!(!dest.exists());
        assert!(run(&[file.clone(), file.clone()]).is_err());
        assert!(!dest.exists());
        let source = file.url.clone();
        file.url = format!("https://example.org/{relative}");
        assert!(run(std::slice::from_ref(&file)).is_err());
        file.url = source;
        let mut changed = bytes.clone();
        changed[10] ^= 1;
        cache::write(tmp.path(), &file.path, &changed).unwrap();
        assert!(
            run(std::slice::from_ref(&file))
                .unwrap_err()
                .contains("SHA-1")
        );
        assert!(!dest.exists());
        cache::write(tmp.path(), &file.path, &bytes).unwrap();
        run(std::slice::from_ref(&file)).unwrap();
        assert_eq!(fs::read(dest.join(name)).unwrap(), b"library");
        assert!(!dest.join("META-INF").exists());
        assert!(!dest.join("lwjgl.sha1").exists());
        assert!(run(&[file]).is_err());
        assert_eq!(fs::read(dest.join(name)).unwrap(), b"library");
    }

    #[test]
    fn rejects_paths_links_special_entries_wrong_platform_and_expansion() {
        let tmp = tempfile::tempdir().unwrap();
        let dest = tmp.path().join("natives");
        fs::create_dir(&dest).unwrap();
        let read = |bytes: &[u8], limit| unpack(bytes, &dest, "dll", &mut { limit });
        for name in [
            "../escape.dll",
            "sub/a.dll",
            "..\\a.dll",
            "C:escape.dll",
            "nul.dll",
            "META-INF/../../escape.dll",
            "liblwjgl.so",
            "inject.class",
            "lib.dll:stream",
        ] {
            assert!(read(&jar(&[name], false), MAX_EXPANDED).is_err(), "{name}");
        }
        assert!(read(&jar(&["lwjgl.dll"], true), MAX_EXPANDED).is_err());
        assert!(read(&jar(&["lwjgl.dll"], false), 6).is_err());
        let mut mismatched = jar(&["lwjgl.dll"], false);
        mismatched[30] = b'x';
        assert!(read(&mismatched, MAX_EXPANDED).is_err());
        assert!(!tmp.path().join("escape.dll").exists());
        assert!(dest.read_dir().unwrap().next().is_none());
    }
}
