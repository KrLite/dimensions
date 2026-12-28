use crate::{
    download::{self, Artifact},
    manifest::{self, cache},
};
use serde::{Deserialize, Deserializer, de};
use sha1::{Digest, Sha1};
use std::{
    borrow::Cow,
    collections::BTreeMap,
    fmt,
    fs::File,
    io::{self, BufReader, ErrorKind, Read, Seek, Write},
    path::{self, Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, atomic::AtomicBool},
};
use tempfile::NamedTempFile;
use zip::ZipArchive;

const BACKGROUND: &str = "minecraft/textures/gui/title/background";
const MAX_FACE: u64 = 16 * 1024 * 1024;

pub fn load(root: &Path, version: &str) -> Result<Vec<String>, String> {
    if !manifest::supported_id(version) {
        return Err(format!("Unsupported Minecraft version: {version}"));
    }
    let runtime = path::absolute(root)
        .map_err(|e| e.to_string())?
        .join("runtime");
    let load = || {
        load_version(&runtime, version).map_err(|e| format!("Minecraft {version} panorama: {e}"))
    };
    if download::offline() {
        return load();
    }
    // Share the entire acquisition, including index and object requests, without locking during I/O.
    type Fetch = Arc<OnceLock<Result<Vec<String>, String>>>;
    static FETCHES: Mutex<BTreeMap<PathBuf, Fetch>> = Mutex::new(BTreeMap::new());
    let key = runtime.join(version);
    let fetch = FETCHES
        .lock()
        .unwrap()
        .entry(key.clone())
        .or_default()
        .clone();
    fetch
        .get_or_init(|| {
            let result = load();
            FETCHES.lock().unwrap().remove(&key);
            result
        })
        .clone()
}

pub fn extract(root: &Path, version: &str) -> Result<Vec<String>, String> {
    let runtime = path::absolute(root)
        .map_err(|e| e.to_string())?
        .join("runtime");
    // Only the legacy extract API accepts a bundled version without its client pin.
    if manifest::cached_client(&runtime, version)?.is_none() {
        return jar_faces(&runtime, version, None)
            .map_err(|e| format!("Minecraft {version} panorama: {e}"));
    }
    download::cache_only(true, || load(root, version))
}

fn fetch(runtime: &Path, files: &[Artifact]) -> io::Result<()> {
    download::fetch_game(
        runtime,
        files,
        &AtomicBool::new(false),
        &|_, _, _, _| {},
        crate::network::mirror(
            runtime
                .parent()
                .ok_or_else(|| io::Error::other("Missing data root"))?,
        )
        .map_err(io::Error::other)?,
    )
    .map_err(io::Error::other)
}

fn read_metadata(runtime: &Path, pin: &Artifact) -> io::Result<Option<Vec<u8>>> {
    let Some(bytes) = cache::read(runtime, &pin.path, pin.size)? else {
        return Ok(None);
    };
    verify(pin, bytes.as_slice())?;
    Ok(Some(bytes))
}

fn load_version(runtime: &Path, version: &str) -> io::Result<Vec<String>> {
    let release = manifest::resolve(runtime, version).map_err(io::Error::other)?;
    let metadata = read_metadata(runtime, &release.artifact)?
        .ok_or_else(|| io::Error::other("Missing version metadata"))?;
    let (index, client) = manifest::panorama_files(version, &metadata).map_err(io::Error::other)?;
    let objects = match read_metadata(runtime, &index) {
        Ok(Some(bytes)) => serde_json::from_slice::<FaceIndex>(&bytes)?.objects,
        Ok(None) if download::offline() => Vec::new(),
        Err(e) if download::offline() => return Err(e),
        _ => {
            fetch(runtime, std::slice::from_ref(&index))?;
            let bytes = read_metadata(runtime, &index)?
                .ok_or_else(|| io::Error::other("Missing asset index"))?;
            serde_json::from_slice::<FaceIndex>(&bytes)?.objects
        }
    };
    if objects.is_empty() {
        // Older releases keep the actual images in the JAR, even on installs without an index.
        return jar_faces(runtime, version, Some(&client));
    }
    if !download::offline() {
        fetch(runtime, &objects)?;
    }
    cached(runtime, version, |i, _, bytes| {
        let face = &objects[i];
        let file = cache::open(runtime, &face.path, Some(face.size))?
            .ok_or_else(|| io::Error::other("Missing panorama object"))?;
        read_face(file, face.size, bytes)?;
        verify(face, bytes.as_slice())
    })
}

#[derive(Deserialize)]
struct FaceIndex {
    #[serde(deserialize_with = "faces")]
    objects: Vec<Artifact>,
}

// Skip unrelated values without materializing the full asset list or using logical names as paths.
fn faces<'de, D: Deserializer<'de>>(decoder: D) -> Result<Vec<Artifact>, D::Error> {
    #[derive(Deserialize)]
    struct Name<'a>(#[serde(borrow)] Cow<'a, str>);
    struct Faces;

    impl<'de> de::Visitor<'de> for Faces {
        type Value = Vec<Artifact>;

        fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.write_str("an asset object map")
        }

        fn visit_map<M: de::MapAccess<'de>>(self, mut map: M) -> Result<Self::Value, M::Error> {
            let mut faces = BTreeMap::new();
            while let Some(Name(name)) = map.next_key()? {
                let Some([i @ b'0'..=b'5']) = name
                    .strip_prefix(BACKGROUND)
                    .and_then(|s| s.strip_prefix("/panorama_"))
                    .and_then(|s| s.strip_suffix(".png"))
                    .map(str::as_bytes)
                else {
                    map.next_value::<de::IgnoredAny>()?;
                    continue;
                };
                let face = map.next_value::<manifest::Object>()?.artifact();
                if !(57..=MAX_FACE).contains(&face.size) || faces.insert(*i, face).is_some() {
                    return Err(de::Error::custom("Invalid panorama object"));
                }
            }
            if !faces.is_empty() && faces.len() != 6 {
                return Err(de::Error::custom("Incomplete panorama in asset index"));
            }
            Ok(faces.into_values().collect())
        }
    }
    decoder.deserialize_map(Faces)
}

fn jar_faces(runtime: &Path, version: &str, client: Option<&Artifact>) -> io::Result<Vec<String>> {
    let file = match (open_client(runtime, version, client), client) {
        (Err(_), Some(client)) if !download::offline() => {
            fetch(runtime, std::slice::from_ref(client))?;
            open_client(runtime, version, Some(client))?
        }
        (result, _) => result?,
    };
    let mut archive = ZipArchive::new(BufReader::new(file))?;
    cached(runtime, version, |_, name, bytes| {
        let entry = archive.by_name(&format!("assets/{BACKGROUND}/{name}"))?;
        let size = entry.size();
        if !entry.is_file() || !(57..=MAX_FACE).contains(&size) {
            return Err(io::Error::other(format!("Invalid entry: {name}")));
        }
        read_face(entry, size, bytes)
    })
}

fn read_face(input: impl Read, size: u64, bytes: &mut Vec<u8>) -> io::Result<()> {
    bytes.reserve(size as usize);
    input.take(size + 1).read_to_end(bytes)?;
    if bytes.len() as u64 != size {
        return Err(io::Error::other("Invalid panorama size"));
    }
    Ok(())
}

fn cached(
    runtime: &Path,
    version: &str,
    mut read: impl FnMut(usize, &str, &mut Vec<u8>) -> io::Result<()>,
) -> io::Result<Vec<String>> {
    let dir = cache::checked_path(
        runtime,
        Path::new(&format!("versions/{version}/panorama")),
        false,
    )?;
    cache::directory(&dir, true)?;
    let mut paths = Vec::with_capacity(6);
    let mut pending = Vec::new();
    let mut bytes = Vec::new();
    let mut side = None;
    for i in 0..6 {
        let name = format!("panorama_{i}.png");
        bytes.clear();
        read(i, &name, &mut bytes)?;
        if !bytes.starts_with(b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR")
            || !bytes.ends_with(b"\0\0\0\0IEND\xaeB`\x82")
        {
            return Err(io::Error::other(format!("Invalid PNG: {name}")));
        }
        let width = u32::from_be_bytes(bytes[16..20].try_into().unwrap());
        if !(2..=4096).contains(&width)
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
    // Don't publish replacements until all six faces pass integrity and dimension checks.
    for (i, temp) in pending {
        temp.persist(&paths[i]).map_err(|e| e.error)?;
    }
    Ok(paths)
}

fn open_client(runtime: &Path, version: &str, client: Option<&Artifact>) -> io::Result<File> {
    let jar = format!("versions/{version}/{version}.jar");
    let mut file = cache::open(runtime, Path::new(&jar), None)?
        .ok_or_else(|| io::Error::other("Missing client JAR"))?;
    if let Some(client) = client {
        verify(client, &mut file)?;
        file.rewind()?;
    }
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
    use serde_json::json;
    use std::fs;
    use zip::{ZipWriter, write::SimpleFileOptions};

    const VERSION: &str = "26.3";
    const EMPTY: &[u8] = br#"{"objects":{}}"#;
    const PLACEHOLDER: &str = "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAIAAACQd1PeAAAADElEQVR4nGNg4BcHAAA5ACdvWJCsAAAAAElFTkSuQmCC";
    const FACE: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEElEQVR4nGPQ4BcHIgYIBQAI2gE5l3LsXwAAAABJRU5ErkJggg==";
    const OTHER: &str = "iVBORw0KGgoAAAANSUhEUgAAAAIAAAACCAIAAAD91JpzAAAAEElEQVR4nGMI4BcHIgYIBQAN2gHZ80U/HgAAAABJRU5ErkJggg==";

    fn jar(root: &Path, count: usize) -> Vec<u8> {
        let png = STANDARD.decode(FACE).unwrap();
        write_jar(root, count, &png);
        png
    }

    fn write_jar(root: &Path, count: usize, png: &[u8]) {
        let dir = root.join("runtime/versions/26.3");
        fs::create_dir_all(&dir).unwrap();
        let mut zip = ZipWriter::new(File::create(dir.join("26.3.jar")).unwrap());
        for i in (0..count).rev() {
            zip.start_file(
                format!("assets/{BACKGROUND}/panorama_{i}.png"),
                SimpleFileOptions::default(),
            )
            .unwrap();
            zip.write_all(png).unwrap();
        }
        zip.finish().unwrap();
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
        let pin = crate::download::cache_only(true, || {
            manifest::resolve(&root.path().join("runtime"), VERSION)
        })
        .unwrap()
        .artifact;
        fs::write(
            root.path().join("runtime").join(pin.path),
            vec![0; pin.size as usize],
        )
        .unwrap();
        assert!(extract(root.path(), VERSION).unwrap_err().contains("SHA-1"));
    }

    fn pin(runtime: &Path, bytes: &[u8], id: &str, index: &[u8]) {
        let hash = format!("{:x}", Sha1::digest(bytes));
        let index_hash = format!("{:x}", Sha1::digest(index));
        let json = json!({
            "id": VERSION, "mainClass": "net.minecraft.client.main.Main",
            "javaVersion": {"majorVersion": 25, "component": "java-runtime-epsilon"},
            "assetIndex": {"id": id, "sha1": index_hash, "size": index.len(),
                "url": format!("https://piston-meta.mojang.com/v1/packages/{index_hash}/{id}.json")},
            "downloads": {"client": {"sha1": hash, "size": bytes.len(),
                "url": format!("https://piston-data.mojang.com/v1/objects/{hash}/client.jar")}},
            "libraries": []
        })
        .to_string();
        manifest::test_catalog(runtime, VERSION, json.as_bytes());
        cache::write(
            runtime,
            Path::new("versions/26.3/26.3.json"),
            json.as_bytes(),
        )
        .unwrap();
        cache::write(
            runtime,
            Path::new(&format!("assets/indexes/{id}.json")),
            index,
        )
        .unwrap();
    }

    fn index(runtime: &Path, last: &[u8]) -> Vec<u8> {
        let first = STANDARD.decode(FACE).unwrap();
        let mut objects = json!({
            "minecraft/textures/gui/title/background/panorama_6.png": {
                "hash": "0000000000000000000000000000000000000000", "size": 100
            }
        });
        for (png, range) in [(first.as_slice(), 0..5), (last, 5..6)] {
            let hash = format!("{:x}", Sha1::digest(png));
            let path = format!("assets/objects/{}/{hash}", &hash[..2]);
            cache::write(runtime, Path::new(&path), png).unwrap();
            for i in range {
                objects[format!("minecraft/textures/gui/title/background/panorama_{i}.png")] =
                    json!({"hash": hash.to_uppercase(), "size": png.len()});
            }
        }
        serde_json::to_vec(&json!({"objects": objects})).unwrap()
    }

    #[test]
    fn verified_index_replaces_cached_placeholders_and_needs_no_jar_offline() {
        let root = tempfile::tempdir().unwrap();
        let runtime = root.path().join("runtime");
        let placeholder = STANDARD.decode(PLACEHOLDER).unwrap();
        write_jar(root.path(), 6, &placeholder);
        assert!(extract(root.path(), VERSION).is_err());
        let jar = runtime.join("versions/26.3/26.3.jar");
        let client = fs::read(&jar).unwrap();
        let cache = runtime.join("versions/26.3/panorama");
        fs::create_dir_all(&cache).unwrap();
        for i in 0..6 {
            fs::write(cache.join(format!("panorama_{i}.png")), &placeholder).unwrap();
        }
        let last = STANDARD.decode(OTHER).unwrap();
        let index = index(&runtime, &last);
        download::cache_only(true, || {
            pin(&runtime, &client, "34", EMPTY);
            assert!(load(root.path(), VERSION).is_err());
            pin(&runtime, &client, "34", &index);
            let paths = load(root.path(), VERSION).unwrap();
            assert_eq!(paths.len(), 6);
            let first = STANDARD.decode(FACE).unwrap();
            for (i, path) in paths.iter().enumerate() {
                assert_eq!(Path::new(path), cache.join(format!("panorama_{i}.png")));
                assert_eq!(
                    fs::read(path).unwrap().as_slice(),
                    if i == 5 { &last } else { &first }
                );
            }
            fs::remove_file(jar).unwrap();
            assert_eq!(extract(root.path(), VERSION).unwrap(), paths);
            pin(&runtime, &client, "36", EMPTY);
            assert!(load(root.path(), VERSION).is_err());
            pin(&runtime, &client, "36", &index);
            fs::remove_file(runtime.join("assets/indexes/34.json")).unwrap();
            assert_eq!(load(root.path(), VERSION).unwrap(), paths);
        });
    }

    #[test]
    fn indexed_faces_take_priority_and_reject_bad_pins_even_with_a_valid_jar() {
        let root = tempfile::tempdir().unwrap();
        let runtime = root.path().join("runtime");
        let first = jar(root.path(), 6);
        let client = fs::read(runtime.join("versions/26.3/26.3.jar")).unwrap();
        let last = STANDARD.decode(OTHER).unwrap();
        let index = index(&runtime, &last);
        pin(&runtime, &client, "34", &index);
        download::cache_only(true, || {
            let paths = load(root.path(), VERSION).unwrap();
            assert_eq!(fs::read(&paths[5]).unwrap(), last);
            let hash = format!("{:x}", Sha1::digest(&last));
            let object = runtime.join(format!("assets/objects/{}/{hash}", &hash[..2]));
            fs::write(&object, first).unwrap();
            assert!(load(root.path(), VERSION).is_err());
            fs::remove_file(&object).unwrap();
            assert!(load(root.path(), VERSION).is_err());
            fs::write(&object, &last).unwrap();
            let mut tampered = index;
            tampered[0] ^= 1;
            fs::write(runtime.join("assets/indexes/34.json"), tampered).unwrap();
            assert!(load(root.path(), VERSION).unwrap_err().contains("SHA-1"));
            assert_eq!(fs::read(&paths[5]).unwrap(), last);
        });
    }

    #[test]
    fn unusable_indexed_faces_publish_no_partial_replacements() {
        let root = tempfile::tempdir().unwrap();
        let runtime = root.path().join("runtime");
        let index = index(&runtime, &STANDARD.decode(PLACEHOLDER).unwrap());
        pin(&runtime, b"unused", "34", &index);
        download::cache_only(true, || {
            assert!(
                load(root.path(), VERSION)
                    .unwrap_err()
                    .contains("dimensions")
            );
            assert!(
                !runtime
                    .join("versions/26.3/panorama/panorama_0.png")
                    .exists()
            );
        });
        let mut value: serde_json::Value = serde_json::from_slice(&index).unwrap();
        let name = format!("{BACKGROUND}/panorama_5.png");
        value["objects"][&name]["size"] = json!(MAX_FACE + 1);
        assert!(serde_json::from_value::<FaceIndex>(value.clone()).is_err());
        value["objects"][&name] = json!({"hash": "../", "size": 69});
        assert!(serde_json::from_value::<FaceIndex>(value.clone()).is_err());
        value["objects"].as_object_mut().unwrap().remove(&name);
        assert!(serde_json::from_value::<FaceIndex>(value).is_err());
    }

    #[test]
    fn loads_only_the_requested_verified_client_offline() {
        let root = tempfile::tempdir().unwrap();
        let png = jar(root.path(), 6);
        let runtime = root.path().join("runtime");
        let path = runtime.join("versions/26.3/26.3.jar");
        let mut bytes = fs::read(&path).unwrap();
        pin(&runtime, &bytes, "34", EMPTY);
        download::cache_only(true, || {
            let paths = load(root.path(), VERSION).unwrap();
            assert_eq!(paths.len(), 6);
            for (i, path) in paths.iter().enumerate() {
                assert!(Path::new(path).ends_with(format!("26.3/panorama/panorama_{i}.png")));
                assert_eq!(fs::read(path).unwrap(), png);
            }
            fs::remove_file(runtime.join("assets/indexes/34.json")).unwrap();
            assert_eq!(load(root.path(), VERSION).unwrap(), paths);
            assert!(load(root.path(), "1.21.11").is_err());
            bytes[0] ^= 1;
            fs::write(&path, bytes).unwrap();
            assert!(load(root.path(), VERSION).unwrap_err().contains("SHA-1"));
            fs::remove_file(path).unwrap();
            assert!(load(root.path(), VERSION).is_err());
        });
    }

    #[test]
    fn missing_or_unpinned_client_stays_unavailable_offline() {
        let root = tempfile::tempdir().unwrap();
        download::cache_only(true, || {
            assert!(load(root.path(), VERSION).is_err());
            assert!(!root.path().join("runtime").exists());
            jar(root.path(), 6);
            assert!(load(root.path(), VERSION).is_err());
            assert!(!root.path().join("runtime/versions/26.3/panorama").exists());
        });
    }

    #[test]
    fn checks_client_against_verified_metadata_even_on_cache_hits() {
        let root = tempfile::tempdir().unwrap();
        jar(root.path(), 6);
        let runtime = root.path().join("runtime");
        let path = runtime.join("versions/26.3/26.3.jar");
        let mut bytes = fs::read(&path).unwrap();
        pin(&runtime, &bytes, "34", EMPTY);
        extract(root.path(), VERSION).unwrap();
        bytes[0] ^= 1;
        fs::write(path, bytes).unwrap();
        let error = extract(root.path(), VERSION).unwrap_err();
        assert!(error.to_string().contains("SHA-1"));
    }
}
