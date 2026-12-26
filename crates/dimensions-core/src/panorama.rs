use crate::{download::Artifact, manifest};
use sha1::{Digest, Sha1};
use std::{
    fs::{self, File},
    io::{self, BufReader, ErrorKind, Read, Seek, Write},
    path::{self, Path},
};
use tempfile::NamedTempFile;
use zip::ZipArchive;

const BACKGROUND: &str = "assets/minecraft/textures/gui/title/background";
const MAX_FACE: u64 = 16 * 1024 * 1024;

pub fn extract(root: &Path, version: &str) -> Result<Vec<String>, String> {
    let metadata = manifest::version(version)?;
    cached(root, version, &metadata).map_err(|e| format!("Minecraft {version} panorama: {e}"))
}

fn cached(root: &Path, version: &str, metadata: &Artifact) -> io::Result<Vec<String>> {
    let mut dir = path::absolute(root)?;
    for part in ["runtime", "versions", version] {
        dir.push(part);
        if !dir.symlink_metadata()?.is_dir() {
            return Err(io::Error::other("Invalid runtime directory"));
        }
    }
    let file = open_client(&dir, version, metadata)?;
    let mut archive = ZipArchive::new(BufReader::new(file))?;
    dir.push("panorama");
    fs::create_dir_all(&dir)?;
    if !dir.symlink_metadata()?.is_dir() {
        return Err(io::Error::other("Invalid panorama directory"));
    }
    let mut paths = Vec::with_capacity(6);
    let mut pending = Vec::new();
    let mut bytes = Vec::new();
    let mut side = None;
    for i in 0..6 {
        let name = format!("panorama_{i}.png");
        let entry = archive.by_name(&format!("{BACKGROUND}/{name}"))?;
        let size = entry.size();
        if !entry.is_file() || !(57..=MAX_FACE).contains(&size) {
            return Err(io::Error::other(format!("Invalid entry: {name}")));
        }
        bytes.clear();
        bytes.reserve(size as usize);
        entry.take(size + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 != size
            || !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
            || !bytes.ends_with(b"\0\0\0\0IEND\xaeB`\x82")
        {
            return Err(io::Error::other(format!("Invalid PNG: {name}")));
        }
        let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        if !(1..=4096).contains(&width)
            || bytes[16..20] != bytes[20..24]
            || *side.get_or_insert(width) != width
        {
            return Err(io::Error::other(format!(
                "Invalid panorama dimensions: {name}"
            )));
        }
        let path = dir.join(name);
        if !matches_cache(&path, &bytes)? {
            let mut temp = NamedTempFile::new_in(&dir)?;
            temp.write_all(&bytes)?;
            pending.push((i, temp));
        }
        paths.push(
            path.into_os_string()
                .into_string()
                .map_err(|_| io::Error::other("Invalid UTF-8 panorama path"))?,
        );
    }
    // Don't publish any replacement until all six entries have passed their ZIP CRCs.
    for (i, temp) in pending {
        temp.persist(&paths[i]).map_err(|e| e.error)?;
    }
    Ok(paths)
}

fn open_client(dir: &Path, version: &str, metadata: &Artifact) -> io::Result<File> {
    let jar = dir.join(format!("{version}.jar"));
    if !jar.symlink_metadata()?.is_file() {
        return Err(io::Error::other("Invalid client JAR"));
    }
    let mut file = File::open(&jar)?;
    // A JAR-only cache has no client pin. Never fall back on a broken metadata file.
    let json = jar.with_extension("json");
    match json.symlink_metadata() {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(file),
        Err(e) => return Err(e),
        Ok(info) if info.is_file() && info.len() == metadata.size => (),
        Ok(_) => return Err(io::Error::other("Invalid version metadata")),
    }
    let bytes = fs::read(json)?;
    verify(metadata, &bytes[..])?;
    let (_, classpath) = manifest::parse(version, &bytes).map_err(io::Error::other)?;
    let client = classpath
        .last()
        .ok_or_else(|| io::Error::other("Missing client JAR metadata"))?;
    verify(client, &mut file)?;
    file.rewind()?;
    Ok(file)
}

fn verify(artifact: &Artifact, input: impl Read) -> io::Result<()> {
    let mut hash = Sha1::new();
    let size = io::copy(&mut input.take(artifact.size + 1), &mut hash)?;
    if size != artifact.size
        || !artifact
            .sha1
            .eq_ignore_ascii_case(&format!("{:x}", hash.finalize()))
    {
        return Err(io::Error::other(format!(
            "Size or SHA-1 mismatch: {}",
            artifact.path.display()
        )));
    }
    Ok(())
}

fn matches_cache(path: &Path, bytes: &[u8]) -> io::Result<bool> {
    match path.symlink_metadata() {
        Ok(info) if !info.is_file() => return Err(io::Error::other("Invalid panorama cache file")),
        Ok(info) if info.len() != bytes.len() as u64 => return Ok(false),
        Ok(_) => (),
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(false),
        Err(e) => return Err(e),
    }
    let mut file = File::open(path)?;
    let mut buffer = [0; 16 * 1024];
    for chunk in bytes.chunks(buffer.len()) {
        file.read_exact(&mut buffer[..chunk.len()])?;
        if &buffer[..chunk.len()] != chunk {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};
    use zip::{ZipWriter, write::SimpleFileOptions};

    const VERSION: &str = "26.3";

    fn jar(root: &Path, count: usize) -> Vec<u8> {
        let dir = root.join("runtime/versions/26.3");
        fs::create_dir_all(&dir).unwrap();
        let png = STANDARD
            .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=")
            .unwrap();
        let mut zip = ZipWriter::new(File::create(dir.join("26.3.jar")).unwrap());
        for i in (0..count).rev() {
            zip.start_file(
                format!("{BACKGROUND}/panorama_{i}.png"),
                SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(&png).unwrap();
        }
        zip.finish().unwrap();
        png
    }

    #[test]
    fn orders_faces_reuses_good_files_and_atomically_repairs_corruption() {
        let root = tempfile::tempdir().unwrap();
        let png = jar(root.path(), 6);
        let paths = extract(root.path(), VERSION).unwrap();
        assert_eq!(paths.len(), 6);
        for (i, path) in paths.iter().enumerate() {
            assert!(Path::new(path).is_absolute());
            assert!(Path::new(path).ends_with(format!("panorama_{i}.png")));
            assert_eq!(fs::read(path).unwrap(), png);
        }
        let original = root.path().join("original");
        fs::hard_link(&paths[2], &original).unwrap();
        assert_eq!(extract(root.path(), VERSION).unwrap(), paths);
        let corrupt = vec![0; png.len()];
        fs::write(&original, &corrupt).unwrap();
        assert_eq!(fs::read(&paths[2]).unwrap(), corrupt);
        extract(root.path(), VERSION).unwrap();
        assert_eq!(fs::read(&paths[2]).unwrap(), png);
        assert_eq!(fs::read(original).unwrap(), corrupt);
    }

    #[test]
    fn incomplete_archive_publishes_no_faces() {
        let root = tempfile::tempdir().unwrap();
        jar(root.path(), 5);
        assert!(extract(root.path(), VERSION).is_err());
        let cache = root.path().join("runtime/versions/26.3/panorama");
        assert!(fs::read_dir(cache).unwrap().next().is_none());
    }

    #[test]
    fn rejects_unpinned_versions_and_same_size_metadata_tampering() {
        let root = tempfile::tempdir().unwrap();
        jar(root.path(), 6);
        assert!(extract(root.path(), "../26.3").is_err());
        let pin = manifest::version(VERSION).unwrap();
        fs::write(
            root.path().join("runtime").join(pin.path),
            vec![0; pin.size as usize],
        )
        .unwrap();
        assert!(extract(root.path(), VERSION).unwrap_err().contains("SHA-1"));
    }

    #[test]
    fn checks_client_against_verified_metadata_even_on_cache_hits() {
        let root = tempfile::tempdir().unwrap();
        jar(root.path(), 6);
        let runtime = root.path().join("runtime");
        let path = runtime.join("versions/26.3/26.3.jar");
        let mut bytes = fs::read(&path).unwrap();
        let hash = format!("{:x}", Sha1::digest(&bytes));
        let json = serde_json::json!({
            "id": VERSION, "mainClass": "net.minecraft.client.main.Main",
            "javaVersion": {"majorVersion": 25, "component": "java-runtime-epsilon"},
            "assetIndex": {"id": "34", "sha1": hash, "size": 1,
                "url": format!("https://piston-meta.mojang.com/v1/packages/{hash}/34.json")},
            "downloads": {"client": {"sha1": hash, "size": bytes.len(),
                "url": format!("https://piston-data.mojang.com/v1/objects/{hash}/client.jar")}},
            "libraries": []
        })
        .to_string();
        let mut pin = manifest::version(VERSION).unwrap();
        pin.size = json.len() as u64;
        pin.sha1 = format!("{:x}", Sha1::digest(json.as_bytes()));
        fs::write(runtime.join(&pin.path), json).unwrap();
        cached(root.path(), VERSION, &pin).unwrap();
        bytes[0] ^= 1;
        fs::write(path, bytes).unwrap();
        let error = cached(root.path(), VERSION, &pin).unwrap_err();
        assert!(error.to_string().contains("SHA-1"));
    }
}
