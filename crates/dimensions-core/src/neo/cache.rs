use super::{INSTALLER_SHA256, MAVEN, VERSION};
use crate::{
    download::{self, Progress},
    loader_catalog,
    manifest::cache,
};
use sha2::{Digest, Sha256};
use std::{
    io::{Cursor, Read},
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use zip::ZipArchive;

const MAX_INSTALLER: u64 = 16 * 1024 * 1024;
const CHECKSUM: &str = "NeoForge installer checksum mismatch";

fn digest(bytes: &[u8]) -> Result<&str, String> {
    let bytes = bytes.trim_ascii();
    if bytes.len() != 64 || !bytes.iter().all(u8::is_ascii_hexdigit) {
        return Err("Invalid NeoForge installer SHA-256".into());
    }
    Ok(std::str::from_utf8(bytes).unwrap())
}

fn matches(bytes: &[u8], expected: &str) -> bool {
    expected.eq_ignore_ascii_case(&format!("{:x}", Sha256::digest(bytes)))
}

// Never let a sidecar override the built-in pin. For other builds, only use the
// cached Maven digest offline, and never synthesize one from the local JAR.
pub(super) fn installer(
    cache: &Path,
    version: &str,
    cancel: &AtomicBool,
    progress: &Progress<'_>,
) -> Result<ZipArchive<Cursor<Vec<u8>>>, String> {
    let check = || {
        if cancel.load(Ordering::Acquire) {
            Err("Download cancelled")
        } else {
            Ok(())
        }
    };
    check()?;
    let relative = format!("net/neoforged/neoforge/{version}/neoforge-{version}-installer.jar");
    let path = Path::new("libraries").join(&relative);
    let stamp = path.with_extension("jar.sha256");
    let offline = download::offline();
    let missing = || {
        download::missing(format!(
            "NeoForge {version} installer is not cached. Go online to verify the installation."
        ))
    };
    let sidecar;
    let expected = if version == VERSION {
        INSTALLER_SHA256
    } else {
        sidecar = if offline {
            cache::read(cache, &stamp, 128)
                .map_err(|e| e.to_string())?
                .ok_or_else(missing)?
        } else {
            loader_catalog::fetch(&format!("{MAVEN}{relative}.sha256"))?
                .with_config()
                .limit(128)
                .read_to_vec()
                .map_err(|e| e.to_string())?
        };
        digest(&sidecar).map_err(|error| {
            if offline {
                download::missing(error)
            } else {
                error
            }
        })?
    };
    check()?;
    let (bytes, transferred) =
        match cache::read(cache, &path, MAX_INSTALLER).map_err(|e| e.to_string())? {
            Some(bytes) if matches(&bytes, expected) => (bytes, 0),
            Some(_) if offline => return Err(download::missing(CHECKSUM)),
            None if offline => return Err(missing()),
            _ => {
                let body = loader_catalog::fetch(&format!("{MAVEN}{relative}"))?;
                let len = body.content_length().unwrap_or_default();
                if len > MAX_INSTALLER {
                    return Err("NeoForge installer too large".into());
                }
                progress(0, 1, 0, len);
                let mut reader = body.into_reader().take(MAX_INSTALLER + 1);
                let mut bytes = Vec::with_capacity(len as usize);
                loop {
                    check()?;
                    let n = reader
                        .by_ref()
                        .take(64 * 1024)
                        .read_to_end(&mut bytes)
                        .map_err(|e| e.to_string())?;
                    if n == 0 {
                        break;
                    }
                    if bytes.len() as u64 > MAX_INSTALLER {
                        return Err("NeoForge installer too large".into());
                    }
                }
                if !matches(&bytes, expected) {
                    return Err(CHECKSUM.into());
                }
                let size = bytes.len() as u64;
                (bytes, size)
            }
        };
    check()?;
    if transferred != 0 {
        cache::write(cache, &path, &bytes).map_err(|e| e.to_string())?;
    }
    if version != VERSION
        && !offline
        && cache::read(cache, &stamp, 128)
            .map_err(|e| e.to_string())?
            .as_deref()
            != Some(expected.as_bytes())
    {
        cache::write(cache, &stamp, expected.as_bytes()).map_err(|e| e.to_string())?;
    }
    progress(1, 1, transferred, 0);
    // Parse and extract from these same authenticated bytes, never a reopened cache path.
    ZipArchive::new(Cursor::new(bytes)).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    use zip::{ZipWriter, write::SimpleFileOptions};

    #[test]
    fn offline_requires_the_matching_sidecar_and_cannot_replace_the_pin() {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path();
        let store = |path: &Path, bytes: &[u8]| cache::write(root, path, bytes);
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("version.json", SimpleFileOptions::default())
            .unwrap();
        zip.write_all(b"{}").unwrap();
        let bytes = zip.finish().unwrap().into_inner();
        let hash = format!("{:x}", Sha256::digest(&bytes));
        download::cache_only(true, || {
            for version in [VERSION, "26.3.0.118"] {
                let path = std::path::PathBuf::from(format!(
                    "libraries/net/neoforged/neoforge/{version}/neoforge-{version}-installer.jar"
                ));
                let stamp = path.with_extension("jar.sha256");
                let open = || installer(root, version, &AtomicBool::new(false), &|_, _, _, _| {});
                store(&path, &bytes).unwrap();
                assert!(open().is_err());
                store(&stamp, hash.as_bytes()).unwrap();
                if version == VERSION {
                    assert_eq!(open().unwrap_err(), CHECKSUM);
                } else {
                    assert_eq!(open().unwrap().by_index(0).unwrap().name(), "version.json");
                    store(&stamp, &[b'z'; 64]).unwrap();
                    assert!(open().unwrap_err().contains("SHA-256"));
                    store(&stamp, hash.as_bytes()).unwrap();
                    store(&path, b"not a zip").unwrap();
                    assert_eq!(open().unwrap_err(), CHECKSUM);
                }
            }
        });
    }
}
